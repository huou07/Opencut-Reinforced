import 'dart:async';
import 'dart:convert';
import 'dart:math' as math;

import 'package:crypto/crypto.dart';
import 'package:flutter/foundation.dart';

import 'project_error_message.dart';
import 'project_gateway.dart';
import 'remote_project_gateway.dart';

enum WebUploadKind { media, project }

enum WebUploadStatus {
  queued,
  starting,
  uploading,
  finishing,
  done,
  cancelled,
  error,
}

class WebUploadException implements Exception {
  const WebUploadException(this.code, this.message);

  final String code;
  final String message;

  @override
  String toString() => '$code: $message';
}

class WebUploadFile {
  const WebUploadFile({
    required this.name,
    required this.size,
    required this.readRange,
  });

  final String name;
  final int size;
  final Future<Uint8List> Function(int start, int end) readRange;
}

class WebUploadJob {
  WebUploadJob({required this.id, required this.file, required this.kind})
    : name = file.name,
      size = file.size;

  final String id;
  final WebUploadFile file;
  final WebUploadKind kind;
  final String name;
  final int size;

  WebUploadStatus status = WebUploadStatus.queued;
  int received = 0;
  int chunkSize = 1024 * 1024;
  String uploadId = '';
  String error = '';
  String resultPath = '';
  String? resultSha256;
  bool cancelled = false;
  bool retryExisting = false;

  double get progress {
    if (size <= 0) return status == WebUploadStatus.done ? 1 : 0;
    return (received / size).clamp(0.0, 1.0).toDouble();
  }
}

class _DigestSink implements Sink<Digest> {
  Digest? _value;

  Digest get value => _value!;

  @override
  void add(Digest data) {
    _value = data;
  }

  @override
  void close() {}
}

typedef WebUploadDone = Future<void> Function(WebUploadJob job);

/// Resumable chunked uploads with SHA-256 verification.
class WebUploadController extends ChangeNotifier {
  WebUploadController({
    required this.transport,
    this.onJobDone,
    this.maxConcurrent = 2,
  });

  final RemoteProjectTransport transport;
  final WebUploadDone? onJobDone;
  final int maxConcurrent;
  final List<WebUploadJob> _jobs = [];
  int _active = 0;
  int _sequence = 0;
  bool _disposed = false;

  List<WebUploadJob> get jobs => List.unmodifiable(_jobs);

  List<String> enqueue(List<WebUploadFile> files) {
    final ids = <String>[];
    for (final file in files) {
      final kind = file.name.toLowerCase().endsWith('.orproj')
          ? WebUploadKind.project
          : WebUploadKind.media;
      final job = WebUploadJob(
        id: 'upload-${++_sequence}',
        file: file,
        kind: kind,
      );
      _jobs.add(job);
      ids.add(job.id);
    }
    _notify();
    _pump();
    return ids;
  }

  WebUploadJob? jobById(String id) => _job(id);

  Future<void> cancel(String id) async {
    final job = _job(id);
    if (job == null || job.status == WebUploadStatus.done) return;
    job.cancelled = true;
    if (job.uploadId.isNotEmpty) {
      try {
        await transport.post('/api/uploads/${job.uploadId}/cancel', const {});
      } catch (_) {}
    }
    job.status = WebUploadStatus.cancelled;
    _notify();
  }

  void retry(String id) {
    final job = _job(id);
    if (job == null) return;
    job.cancelled = false;
    job.error = '';
    job.received = 0;
    job.retryExisting = job.uploadId.isNotEmpty;
    job.status = WebUploadStatus.queued;
    _notify();
    _pump();
  }

  void dismiss(String id) {
    _jobs.removeWhere((job) => job.id == id);
    _notify();
  }

  WebUploadJob? _job(String id) {
    for (final job in _jobs) {
      if (job.id == id) return job;
    }
    return null;
  }

  void _notify() {
    if (!_disposed) notifyListeners();
  }

  void _pump() {
    while (_active < maxConcurrent) {
      WebUploadJob? next;
      for (final job in _jobs) {
        if (job.status == WebUploadStatus.queued) {
          next = job;
          break;
        }
      }
      if (next == null) break;
      _active += 1;
      unawaited(
        _run(next).whenComplete(() {
          _active -= 1;
          _pump();
        }),
      );
    }
  }

  Future<void> _run(WebUploadJob job) async {
    if (job.cancelled) return;
    job.status = WebUploadStatus.starting;
    job.error = '';
    _notify();
    try {
      final transport = this.transport;
      if (transport is! RemoteChunkUploadTransport) {
        throw const WebUploadException(
          'WEB_UPLOAD_UNSUPPORTED',
          'This surface cannot send chunks to the host.',
        );
      }
      final uploader = transport as RemoteChunkUploadTransport;
      if (job.uploadId.isNotEmpty) {
        if (job.retryExisting) {
          job.retryExisting = false;
          try {
            await transport.post(
              '/api/uploads/${job.uploadId}/retry',
              const {},
            );
            job.received = 0;
          } catch (_) {
            job.uploadId = '';
          }
        } else {
          try {
            final status = await transport.get('/api/uploads/${job.uploadId}');
            job.received = _int(status['received']);
            final chunkSize = _int(status['chunk_size']);
            if (chunkSize > 0) job.chunkSize = chunkSize;
          } catch (_) {
            job.uploadId = '';
          }
        }
      }
      if (job.uploadId.isEmpty) {
        final session = await transport.post('/api/uploads/start', {
          'name': job.name,
          'size': job.size,
          'kind': job.kind == WebUploadKind.project ? 'project' : 'media',
        });
        job.uploadId = '${session['upload_id'] ?? ''}';
        job.chunkSize = math.max(64 * 1024, _int(session['chunk_size']));
        job.received = _int(session['received']);
        if (job.uploadId.isEmpty) {
          throw const WebUploadException(
            'WEB_UPLOAD_START_FAILED',
            'The host did not create an upload session.',
          );
        }
      }

      final digestSink = _DigestSink();
      final hasher = sha256.startChunkedConversion(digestSink);
      if (job.received > 0) {
        final prefix = await job.file.readRange(0, job.received);
        hasher.add(prefix);
      }
      job.status = WebUploadStatus.uploading;
      _notify();

      await _uploadChunks(job, uploader, hasher);
      if (job.cancelled) return;
      job.status = WebUploadStatus.finishing;
      _notify();
      hasher.close();
      final digest = digestSink.value.toString();
      final result = await transport.post(
        '/api/uploads/${job.uploadId}/finish',
        {'size': job.size, 'sha256': digest},
      );
      if (result['succeeded'] == false) {
        throw WebUploadException(
          '${result['error_code'] ?? 'WEB_UPLOAD_REFUSED'}',
          '${result['message'] ?? 'The host refused the upload.'}',
        );
      }
      job.status = WebUploadStatus.done;
      job.received = job.size;
      job.resultPath = '${result['path'] ?? ''}';
      job.resultSha256 = result['sha256'] is String
          ? result['sha256'] as String
          : digest;
      _notify();
      try {
        await onJobDone?.call(job);
      } catch (_) {}
    } catch (error) {
      if (job.cancelled) {
        job.status = WebUploadStatus.cancelled;
      } else if (error is ProjectGatewayException) {
        job.status = WebUploadStatus.error;
        job.error = '${error.code}: ${projectErrorMessage(error)}';
      } else if (error is WebUploadException) {
        job.status = WebUploadStatus.error;
        job.error = '${error.code}: ${error.message}';
      } else {
        job.status = WebUploadStatus.error;
        job.error = '$error';
      }
      _notify();
    }
  }

  Future<void> _uploadChunks(
    WebUploadJob job,
    RemoteChunkUploadTransport uploader,
    ByteConversionSink hasher,
  ) async {
    while (job.received < job.size) {
      if (job.cancelled) {
        await _cancelRemote(job);
        return;
      }
      final offset = job.received;
      final end = math.min(job.size, offset + job.chunkSize);
      final chunk = await job.file.readRange(offset, end);
      await _uploadChunk(job, uploader, hasher, offset, end, chunk);
    }
  }

  Future<void> _uploadChunk(
    WebUploadJob job,
    RemoteChunkUploadTransport uploader,
    ByteConversionSink hasher,
    int offset,
    int end,
    Uint8List chunk,
  ) async {
    var attempt = 0;
    while (true) {
      if (job.cancelled) return;
      try {
        final answer = await uploader.putBytes(
          '/api/uploads/${job.uploadId}/chunk?offset=$offset',
          chunk,
        );
        hasher.add(chunk);
        job.received = _int(answer['next_offset'], fallback: end);
        _notify();
        return;
      } on ProjectGatewayException catch (error) {
        attempt += 1;
        if (attempt >= 3) {
          throw WebUploadException(error.code, projectErrorMessage(error));
        }
        await Future<void>.delayed(Duration(milliseconds: 300 * attempt));
        try {
          final status = await transport.get('/api/uploads/${job.uploadId}');
          final hostReceived = _int(status['received']);
          if (hostReceived == offset) continue;
          if (hostReceived == end) {
            hasher.add(chunk);
            job.received = hostReceived;
            _notify();
            return;
          }
          job.received = hostReceived;
          _notify();
          throw const WebUploadException(
            'WEB_UPLOAD_OFFSET_MISMATCH',
            'The host restarted the upload. Press Retry to resume it.',
          );
        } on WebUploadException {
          rethrow;
        } catch (_) {
          continue;
        }
      }
    }
  }

  Future<void> _cancelRemote(WebUploadJob job) async {
    if (job.uploadId.isEmpty) return;
    try {
      await transport.post('/api/uploads/${job.uploadId}/cancel', const {});
    } catch (_) {}
  }

  static int _int(Object? value, {int fallback = 0}) {
    if (value is int) return value;
    if (value is num) return value.toInt();
    if (value is String) return int.tryParse(value) ?? fallback;
    return fallback;
  }

  @override
  void dispose() {
    _disposed = true;
    super.dispose();
  }
}
