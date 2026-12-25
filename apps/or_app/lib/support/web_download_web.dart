import 'dart:async';
import 'dart:convert';
import 'dart:js_interop';

import 'package:flutter/foundation.dart';
import 'package:web/web.dart' as web;

import 'web_download_base.dart';

class _BrowserDownloadTask implements WebDownloadTask {
  _BrowserDownloadTask({
    required this.url,
    required this.name,
    required int size,
    required this.lowData,
  }) : _total = size,
       _progress = ValueNotifier<WebDownloadProgress>(
         WebDownloadProgress(status: WebDownloadStatus.idle, total: size),
       );

  static const int _rangeChunkBytes = 4 * 1024 * 1024;

  final String url;
  final String name;
  final bool lowData;
  final ValueNotifier<WebDownloadProgress> _progress;
  final List<Uint8List> _chunks = [];
  int _received = 0;
  int _total;
  bool _resumed = false;
  bool _running = false;
  bool _cancelled = false;
  bool _done = false;
  web.AbortController? _abort;

  @override
  ValueListenable<WebDownloadProgress> get progress => _progress;

  void _update(
    WebDownloadStatus status, {
    String error = '',
    bool resumed = false,
  }) {
    if (_progress.value.status == WebDownloadStatus.done) return;
    _progress.value = WebDownloadProgress(
      status: status,
      received: _received,
      total: _total,
      error: error,
      resumed: _resumed || resumed,
    );
  }

  @override
  void start() {
    if (_running || _done) return;
    unawaited(_run());
  }

  Future<void> _run() async {
    _running = true;
    _cancelled = false;
    _update(WebDownloadStatus.downloading);
    try {
      while (!_cancelled) {
        final headers = <String, String>{};
        if (_received > 0) {
          headers['range'] =
              'bytes=$_received-${_received + _rangeChunkBytes - 1}';
          _resumed = true;
        } else {
          headers['range'] = 'bytes=0-${_rangeChunkBytes - 1}';
        }
        if (lowData) headers['x-or-low-data'] = '1';
        final abort = web.AbortController();
        _abort = abort;
        final response = await web.window
            .fetch(
              url.toJS,
              web.RequestInit(
                method: 'GET',
                headers: headers.jsify() as web.HeadersInit,
                signal: abort.signal,
              ),
            )
            .toDart;
        if (_cancelled) {
          _update(WebDownloadStatus.cancelled);
          return;
        }
        if (response.status == 416) {
          _finish();
          return;
        }
        if (!response.ok) {
          String message = 'Download failed (${response.status})';
          try {
            final text = (await response.text().toDart).toDart;
            final decoded = jsonDecode(text);
            if (decoded is Map && decoded['message'] is String) {
              message = decoded['message'] as String;
            }
          } catch (_) {}
          throw StateError(message);
        }
        final status = response.status;
        final contentRange = response.headers.get('content-range');
        if (contentRange != null) {
          final slash = contentRange.lastIndexOf('/');
          if (slash >= 0) {
            final total = int.tryParse(contentRange.substring(slash + 1));
            if (total != null) _total = total;
          }
        }
        if (status == 200 && _received > 0) {
          _chunks.clear();
          _received = 0;
          _resumed = false;
        }
        final buffer = await response.arrayBuffer().toDart;
        final bytes = buffer.toDart.asUint8List();
        if (bytes.isEmpty) {
          if (_total > 0 && _received >= _total) {
            _finish();
            return;
          }
          throw StateError('The host returned an empty download.');
        }
        _chunks.add(bytes);
        _received += bytes.length;
        if (status == 200) {
          _total = _received;
          _update(WebDownloadStatus.downloading);
          _finish();
          return;
        }
        if (_total <= 0) _total = _received;
        _update(WebDownloadStatus.downloading);
        if (_received >= _total) {
          _finish();
          return;
        }
      }
      _update(WebDownloadStatus.cancelled);
    } catch (error) {
      if (_cancelled) {
        _update(WebDownloadStatus.cancelled);
      } else {
        _update(WebDownloadStatus.error, error: '$error');
      }
    } finally {
      _abort = null;
      _running = false;
    }
  }

  void _finish() {
    _done = true;
    final blob = web.Blob(
      <web.BlobPart>[for (final chunk in _chunks) chunk.toJS].toJS,
      web.BlobPropertyBag(type: 'application/octet-stream'),
    );
    final objectUrl = web.URL.createObjectURL(blob);
    final anchor = web.document.createElement('a') as web.HTMLAnchorElement
      ..href = objectUrl
      ..download = name;
    web.document.body?.appendChild(anchor);
    anchor.click();
    anchor.remove();
    Timer(const Duration(seconds: 5), () {
      try {
        web.URL.revokeObjectURL(objectUrl);
      } catch (_) {}
    });
    _progress.value = WebDownloadProgress(
      status: WebDownloadStatus.done,
      received: _received,
      total: _total > 0 ? _total : _received,
      resumed: _resumed,
    );
  }

  @override
  void cancel() {
    if (_done) return;
    _cancelled = true;
    try {
      _abort?.abort();
    } catch (_) {}
    _update(WebDownloadStatus.cancelled);
  }

  @override
  void dispose() {
    cancel();
    _progress.dispose();
  }
}

WebDownloadTask createWebDownloadTask({
  required String url,
  required String name,
  required int size,
  bool lowData = false,
}) => _BrowserDownloadTask(url: url, name: name, size: size, lowData: lowData);
