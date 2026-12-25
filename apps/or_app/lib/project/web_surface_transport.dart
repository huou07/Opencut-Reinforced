import 'dart:async';
import 'dart:convert';
import 'dart:js_interop';
import 'dart:typed_data';

import 'package:web/web.dart' as web;

import '../support/web_build_tag.dart';
import '../support/web_low_data.dart';
import 'project_gateway.dart';
import 'remote_project_gateway.dart';

/// The browser's end of the host surface: `fetch` against the page's own origin.
///
/// Same origin, not an address the page carries: the surface is served by the
/// desktop window, so the page and the API arrive from the same place and no
/// configuration can point the UI at somebody else's project.
class WebSurfaceTransport
    implements
        RemoteProjectTransport,
        RemoteBinaryTransport,
        RemoteBinaryMetaTransport,
        RemoteBinaryPostMetaTransport,
        RemoteBinaryPostJsonMetaTransport,
        RemoteUploadTransport,
        RemoteChunkUploadTransport {
  WebSurfaceTransport({this.origin = ''}) {
    if (!_loggedBuildTag) {
      _loggedBuildTag = true;
      try {
        web.console.log('OR_WEB_BUILD $kOrBuildTag'.toJS);
      } catch (_) {
        // A host without console still serves the page.
      }
    }
  }

  static bool _loggedBuildTag = false;

  /// Empty means "whatever origin served this page".
  final String origin;

  /// Reads a path whose body is not JSON — the preview's still is a PNG.
  ///
  /// `Response.arrayBuffer` rather than `text`: decoding a PNG as text would replace
  /// every byte that is not valid UTF-8 and hand the decoder a picture that is not the
  /// one the host drew.
  @override
  Future<Uint8List> getBytes(String path) async =>
      (await getBytesWithMeta(path)).bytes;

  @override
  Future<RemoteBinaryReply> getBytesWithMeta(String path) async {
    final response = await web.window
        .fetch('$origin$path'.toJS, web.RequestInit(method: 'GET'))
        .toDart;
    return _binaryReply(response, path);
  }

  @override
  Future<RemoteBinaryReply> postBytesWithMeta(String path) async {
    final response = await web.window
        .fetch(
          '$origin$path'.toJS,
          web.RequestInit(
            method: 'POST',
            headers:
                {'content-type': 'application/json'}.jsify() as web.HeadersInit,
            body: '{}'.toJS,
          ),
        )
        .toDart;
    return _binaryReply(response, path);
  }

  @override
  Future<RemoteBinaryReply> postBytesJsonWithMeta(
    String path,
    Map<String, Object?> body,
  ) async {
    final response = await web.window
        .fetch(
          '$origin$path'.toJS,
          web.RequestInit(
            method: 'POST',
            headers:
                {'content-type': 'application/json'}.jsify() as web.HeadersInit,
            body: jsonEncode(body).toJS,
          ),
        )
        .toDart;
    return _binaryReply(response, path);
  }

  Future<RemoteBinaryReply> _binaryReply(
    web.Response response,
    String path,
  ) async {
    final buffer = await response.arrayBuffer().toDart;
    final bytes = buffer.toDart.asUint8List();
    if (!response.ok) {
      throw ProjectGatewayException(
        'WEB_HTTP_${response.status}',
        'the host refused $path',
      );
    }
    if (bytes.isEmpty) {
      throw const ProjectGatewayException(
        'WEB_FRAME_EMPTY',
        'the host answered with no picture',
      );
    }
    final headers = <String, String>{};
    for (final name in const [
      'content-type',
      'x-or-server-ms',
      'server-timing',
      'x-or-preview-preset',
      'x-or-preview-width',
      'x-or-preview-height',
      'x-or-preview-sequence',
      'x-or-preview-max-fps',
      'x-or-preview-cached',
      'x-or-audio-format',
      'x-or-audio-quality',
      'x-or-audio-bitrate',
      'x-or-audio-channels',
      'x-or-audio-sample-rate',
      'x-or-preview-state-playing',
      'x-or-preview-position-numerator',
      'x-or-preview-position-denominator',
      'x-or-preview-generation',
      'x-or-preview-carries-sound',
      'x-or-preview-content-end-numerator',
      'x-or-preview-content-end-denominator',
      'x-or-preview-frame-rate-numerator',
      'x-or-preview-frame-rate-denominator',
    ]) {
      final value = response.headers.get(name);
      if (value != null) headers[name] = value;
    }
    return RemoteBinaryReply(bytes: bytes, headers: headers);
  }

  @override
  Future<Map<String, Object?>> get(String path) => _send(path, null);

  @override
  Stream<Map<String, Object?>> events() => hostEvents();

  @override
  Future<Map<String, Object?>> post(String path, Map<String, Object?> body) =>
      _send(path, jsonEncode(body));

  /// Sends a body that is a file rather than a JSON message.
  ///
  /// An upload route streams its body to disk, so the file's size is not bounded
  /// by the JSON body limit; the content type is the file's own, which the host
  /// sniffs by probe rather than by header.
  @override
  Future<Map<String, Object?>> postBytes(String path, Uint8List bytes) async {
    final response = await web.window
        .fetch(
          '$origin$path'.toJS,
          web.RequestInit(
            method: 'POST',
            headers:
                {'content-type': 'application/octet-stream'}.jsify()
                    as web.HeadersInit,
            body: bytes.toJS,
          ),
        )
        .toDart;
    final text = (await response.text().toDart).toDart;
    Map<String, Object?> decoded = const {};
    if (text.isNotEmpty) {
      final value = jsonDecode(text);
      if (value is Map<String, Object?>) decoded = value;
    }
    if (!response.ok) {
      final code = decoded['code'] ?? decoded['error_code'];
      final message = decoded['message'];
      throw ProjectGatewayException(
        code is String ? code : 'WEB_HTTP_${response.status}',
        message is String ? message : 'the host refused $path',
      );
    }
    return decoded;
  }

  @override
  Future<Map<String, Object?>> putBytes(String path, Uint8List bytes) async {
    final headers = <String, String>{
      'content-type': 'application/octet-stream',
    };
    if (webLowDataMode().enabled) headers['x-or-low-data'] = '1';
    final response = await web.window
        .fetch(
          '$origin$path'.toJS,
          web.RequestInit(
            method: 'PUT',
            headers: headers.jsify() as web.HeadersInit,
            body: bytes.toJS,
          ),
        )
        .toDart;
    final text = (await response.text().toDart).toDart;
    Map<String, Object?> decoded = const {};
    if (text.isNotEmpty) {
      final value = jsonDecode(text);
      if (value is Map<String, Object?>) decoded = value;
    }
    if (!response.ok) {
      final code = decoded['code'] ?? decoded['error_code'];
      final message = decoded['message'];
      throw ProjectGatewayException(
        code is String ? code : 'WEB_HTTP_${response.status}',
        message is String ? message : 'the host refused $path',
      );
    }
    return decoded;
  }

  Future<Map<String, Object?>> _send(String path, String? body) async {
    final init = body == null
        ? web.RequestInit(method: 'GET')
        : web.RequestInit(
            method: 'POST',
            headers:
                {'content-type': 'application/json'}.jsify() as web.HeadersInit,
            body: body.toJS,
          );
    final response = await web.window.fetch('$origin$path'.toJS, init).toDart;
    final text = (await response.text().toDart).toDart;
    Map<String, Object?> decoded = const {};
    if (text.isNotEmpty) {
      final value = jsonDecode(text);
      if (value is! Map<String, Object?>) {
        throw const ProjectGatewayException(
          'WEB_BAD_ANSWER',
          'the host answered with something that is not an object',
        );
      }
      decoded = value;
    }
    if (!response.ok) {
      final code = decoded['code'] ?? decoded['error_code'];
      final message = decoded['message'];
      throw ProjectGatewayException(
        code is String ? code : 'WEB_HTTP_${response.status}',
        message is String ? message : 'the host refused $path',
      );
    }
    return decoded;
  }
}

/// The host's announcements over `EventSource`.
///
/// The browser reconnects on its own, which is the behaviour a surface wants: the page
/// is a long-lived view of a window that may restart, and a stream that closed silently
/// would leave the timeline stale with nothing to say so.
extension WebSurfaceEvents on WebSurfaceTransport {
  Stream<Map<String, Object?>> hostEvents() {
    final controller = StreamController<Map<String, Object?>>();
    final source = web.EventSource('$origin/api/events');
    for (final kind in const [
      'project_changed',
      'project_saved',
      'session_closing',
      'workspace_changed',
    ]) {
      source.addEventListener(
        kind,
        (web.Event event) {
          final message = event as web.MessageEvent;
          final data = message.data.dartify();
          if (kind == 'workspace_changed') {
            final decoded = data is String ? jsonDecode(data) : data;
            final sequence = decoded is Map && decoded['sequence'] is num
                ? (decoded['sequence'] as num).toInt()
                : 0;
            controller.add({
              'sequence': sequence,
              'kind': 'workspace_changed',
              'project_revision': -1,
              'dirty': false,
            });
            return;
          }
          final parsed = RemoteHostEvent.tryParse(data);
          if (parsed == null) return;
          controller.add({
            'sequence': parsed.sequence,
            'kind': parsed.kind,
            'project_revision': parsed.projectRevision,
            'dirty': parsed.dirty,
          });
          if (!parsed.keepsSession) source.close();
        }.toJS,
      );
    }
    controller.onCancel = () => source.close();
    return controller.stream;
  }
}
