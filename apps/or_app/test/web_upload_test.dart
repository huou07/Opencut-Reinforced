import 'dart:async';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/project/remote_project_gateway.dart';
import 'package:or_app/project/web_upload.dart';

class _Host implements RemoteProjectTransport, RemoteChunkUploadTransport {
  _Host({this.finishError, this.putGate});

  final ProjectGatewayException? finishError;
  final Completer<void>? putGate;
  final List<String> calls = [];
  final Map<String, int> received = {};
  Uint8List bytes = Uint8List(0);
  bool cancelled = false;

  @override
  Future<Map<String, Object?>> get(String path) async {
    calls.add('GET $path');
    if (path.startsWith('/api/uploads/')) {
      return {
        'upload_id': 'upload-1',
        'received': received['upload-1'] ?? 0,
        'chunk_size': 4,
        'state': 'uploading',
      };
    }
    return const {};
  }

  @override
  Future<Map<String, Object?>> post(
    String path,
    Map<String, Object?> body,
  ) async {
    calls.add('POST $path');
    if (path == '/api/uploads/start') {
      received['upload-1'] = 0;
      return {'upload_id': 'upload-1', 'received': 0, 'chunk_size': 4};
    }
    if (path == '/api/uploads/upload-1/chunk') return const {};
    if (path == '/api/uploads/upload-1/finish') {
      final error = finishError;
      if (error != null) throw error;
      return {
        'succeeded': true,
        'kind': 'project',
        'path': '/home/u/demo.orproj',
        'sha256': 'abc',
      };
    }
    if (path == '/api/uploads/upload-1/cancel') {
      cancelled = true;
      return const {'cancelled': true};
    }
    return const {};
  }

  @override
  Future<Map<String, Object?>> putBytes(String path, Uint8List chunk) async {
    calls.add('PUT $path (${chunk.length})');
    final gate = putGate;
    if (gate != null) await gate.future;
    final id = 'upload-1';
    final offset = int.parse(Uri.parse(path).queryParameters['offset']!);
    received[id] = offset + chunk.length;
    return {
      'upload_id': id,
      'received': received[id],
      'next_offset': received[id],
      'complete': false,
    };
  }

  @override
  Stream<Map<String, Object?>> events() =>
      const Stream<Map<String, Object?>>.empty();
}

WebUploadFile _file(int size) => WebUploadFile(
  name: 'demo.orproj',
  size: size,
  readRange: (start, end) async => Uint8List.fromList(
    List<int>.generate(end - start, (i) => (start + i) & 0xff),
  ),
);

Future<void> _waitDone(WebUploadController controller) async {
  for (var i = 0; i < 200; i += 1) {
    final jobs = controller.jobs;
    if (jobs.isNotEmpty &&
        jobs.single.status != WebUploadStatus.queued &&
        jobs.single.status != WebUploadStatus.starting &&
        jobs.single.status != WebUploadStatus.uploading &&
        jobs.single.status != WebUploadStatus.finishing) {
      return;
    }
    await Future<void>.delayed(const Duration(milliseconds: 5));
  }
}

void main() {
  test('a project upload chunks, hashes and finishes once', () async {
    final host = _Host();
    WebUploadJob? completed;
    final controller = WebUploadController(
      transport: host,
      onJobDone: (job) async => completed = job,
    );
    controller.enqueue([_file(140 * 1024)]);
    await _waitDone(controller);

    final job = controller.jobs.single;
    expect(job.status, WebUploadStatus.done);
    expect(job.resultPath, '/home/u/demo.orproj');
    expect(job.resultSha256, isNotEmpty);
    expect(completed, isNotNull);
    expect(
      host.calls.where((call) => call.startsWith('PUT ')),
      hasLength(3),
      reason: 'three 4-byte chunks carry a 9-byte file',
    );
    expect(
      host.calls.where((call) => call == 'POST /api/uploads/upload-1/finish'),
      hasLength(1),
    );
    controller.dispose();
  });

  test(
    'a finish refusal stops the job without retrying a removed session',
    () async {
      final host = _Host(
        finishError: const ProjectGatewayException(
          'WEB_PROJECT_ALREADY_OPEN',
          'This project is already open from another path.',
        ),
      );
      final controller = WebUploadController(transport: host);
      controller.enqueue([_file(140 * 1024)]);
      await _waitDone(controller);

      final job = controller.jobs.single;
      expect(job.status, WebUploadStatus.error);
      expect(job.error, contains('WEB_PROJECT_ALREADY_OPEN'));
      expect(
        host.calls.where((call) => call.startsWith('GET ')),
        isEmpty,
        reason: 'no status read or chunk retry may follow a refused finish',
      );
      expect(host.calls.where((call) => call.startsWith('PUT ')), hasLength(3));
      controller.dispose();
    },
  );

  test('cancel asks the host to drop the session and stops the job', () async {
    final gate = Completer<void>();
    final host = _Host(putGate: gate);
    final controller = WebUploadController(transport: host);
    controller.enqueue([_file(140 * 1024)]);
    for (var i = 0; i < 100; i += 1) {
      if (host.calls.any((call) => call.startsWith('PUT '))) break;
      await Future<void>.delayed(const Duration(milliseconds: 5));
    }
    expect(host.calls.any((call) => call.startsWith('PUT ')), isTrue);
    await controller.cancel(controller.jobs.single.id);
    gate.complete();
    await Future<void>.delayed(const Duration(milliseconds: 20));
    expect(controller.jobs.single.status, WebUploadStatus.cancelled);
    expect(host.cancelled, isTrue);
    expect(
      host.calls.contains('POST /api/uploads/upload-1/finish'),
      isFalse,
      reason: 'a cancelled job must not finish',
    );
    controller.dispose();
  });
}
