// Browser uploads to the host: staging a take returns the path the page then
// hands to the ordinary import. The page itself never writes a file.
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/remote_project_gateway.dart';

class _Host implements RemoteProjectTransport, RemoteUploadTransport {
  _Host(this.answer);

  final Map<String, Object?> answer;
  final List<String> paths = [];
  final List<Uint8List> bodies = [];

  @override
  Future<Map<String, Object?>> get(String path) async => {
    'project_id': 'demo-project',
    'project_instance_id': 'demo-instance',
    'project_revision': 4,
    'name': 'Demo',
    'path': '/home/demo/demo.orproj',
    'dirty': false,
  };

  @override
  Future<Map<String, Object?>> post(
    String path,
    Map<String, Object?> body,
  ) async => throw UnimplementedError('a staged upload sends no JSON request');

  @override
  Future<Map<String, Object?>> postBytes(String path, Uint8List bytes) async {
    paths.add(path);
    bodies.add(Uint8List.fromList(bytes));
    return answer;
  }

  @override
  Stream<Map<String, Object?>> events() =>
      const Stream<Map<String, Object?>>.empty();
}

void main() {
  test('a browser take is staged and answers the host path', () async {
    final answer = <String, Object?>{
      'succeeded': true,
      'source': '/home/demo/imports/browser-voice-1.webm',
    };
    final host = _Host(answer);
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');

    final staged = await gateway.stageUploadedMedia(
      session,
      await gateway.summary(session),
      'browser-voice-1.webm',
      Uint8List.fromList([1, 2, 3, 4]),
    );

    expect(
      host.paths.single,
      '/api/media/upload?name=browser-voice-1.webm&stage=1',
    );
    expect(host.bodies.single, [1, 2, 3, 4]);
    expect(staged.result.succeeded, isTrue);
    expect(staged.source, '/home/demo/imports/browser-voice-1.webm');
  });

  test('a failed stage has no source path', () async {
    final host = _Host(<String, Object?>{
      'succeeded': false,
      'error_code': 'WEB_UPLOAD_UNWRITABLE',
      'message': 'no place to write it',
    });
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');

    final staged = await gateway.stageUploadedMedia(
      session,
      await gateway.summary(session),
      'browser-voice-1.webm',
      Uint8List.fromList([9]),
    );

    expect(staged.result.succeeded, isFalse);
    expect(staged.result.errorCode, 'WEB_UPLOAD_UNWRITABLE');
    expect(staged.source, isEmpty);
  });
}
