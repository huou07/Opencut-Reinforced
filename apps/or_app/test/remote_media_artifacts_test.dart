// Thumbnails and waveforms from the page.
//
// The host makes the picture and answers the key its bytes live under; the page
// reads those bytes back and never learns a cache path. The Rust side is proven by
// `crates/or_web/tests/server.rs::a_page_reads_the_picture_the_window_cached`; this
// lane holds the browser gateway's half of the same contract.
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart'
    show
        ProjectGatewayException,
        ProjectMediaArtifactKind,
        ProjectMediaArtifactRequestState;
import 'package:or_app/project/remote_project_gateway.dart';

class _Host implements RemoteProjectTransport, RemoteBinaryTransport {
  _Host(this.answer, {this.bytes, this.bytesError});

  final Map<String, Object?> answer;
  final Uint8List? bytes;
  final ProjectGatewayException? bytesError;
  final List<Map<String, Object?>> posts = [];
  final List<String> reads = [];

  @override
  Future<Map<String, Object?>> get(String path) async => const {
    'project_id': 'a7f1',
    'project_instance_id': 'b8e2',
    'project_revision': 7,
    'name': 'Fixture',
    'dirty': false,
  };

  @override
  Future<Map<String, Object?>> post(
    String path,
    Map<String, Object?> body,
  ) async {
    posts.add(Map<String, Object?>.from(body));
    return answer;
  }

  @override
  Future<Uint8List> getBytes(String path) async {
    reads.add(path);
    final error = bytesError;
    if (error != null) throw error;
    return bytes ?? Uint8List(0);
  }

  @override
  Stream<Map<String, Object?>> events() =>
      const Stream<Map<String, Object?>>.empty();
}

void main() {
  const mediaId = '8ea59661-666f-4067-9ad1-e92cdeaa470b';

  test('a thumbnail request names the medium and its kind', () async {
    final host = _Host(const {'state': 'ready', 'cache_key': 'b71f00d2'});
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');

    final request = await gateway.requestMediaThumbnail(session, mediaId);

    expect(host.posts.single, {'kind': 'thumbnail', 'media_id': mediaId});
    expect(request.kind, ProjectMediaArtifactKind.thumbnail);
    expect(request.state, ProjectMediaArtifactRequestState.ready);
    expect(request.cacheKey, 'b71f00d2');
  });

  test('a waveform asks for the waveform, not the thumbnail', () async {
    final host = _Host(const {'state': 'ready', 'cache_key': 'c1'});
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');

    await gateway.requestMediaWaveform(session, mediaId);

    expect(host.posts.single['kind'], 'waveform');
  });

  test('the bytes are read under the key the host chose', () async {
    final host = _Host(
      const {'state': 'ready', 'cache_key': 'b71f00d2'},
      bytes: Uint8List.fromList([0x89, 0x50, 0x4e, 0x47]),
    );
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');

    final artifact = await gateway.readMediaArtifact(
      session,
      kind: ProjectMediaArtifactKind.thumbnail,
      cacheKey: 'b71f00d2',
    );

    expect(host.reads.single, contains('kind=thumbnail'));
    expect(host.reads.single, contains('key=b71f00d2'));
    expect(artifact, isNotNull);
    expect(artifact!.mimeType, 'image/png');
    expect(artifact.bytes, [0x89, 0x50, 0x4e, 0x47]);
  });

  test('a key the cache no longer has is not an error', () async {
    final host = _Host(
      const {'state': 'ready', 'cache_key': 'gone'},
      bytesError: const ProjectGatewayException(
        'WEB_HTTP_404',
        'the host refused /api/media/artifact',
      ),
    );
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');

    expect(
      await gateway.readMediaArtifact(
        session,
        kind: ProjectMediaArtifactKind.thumbnail,
        cacheKey: 'gone',
      ),
      isNull,
    );
  });

  test('a host with no cache answers a failure the row can show', () async {
    final host = _Host(const {
      'state': 'failed',
      'error_code': 'WEB_ARTIFACT_UNSUPPORTED',
      'message': 'this window has no media cache to draw from',
    });
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');

    final request = await gateway.requestMediaThumbnail(session, mediaId);

    expect(request.state, ProjectMediaArtifactRequestState.failed);
    expect(request.errorCode, 'WEB_ARTIFACT_UNSUPPORTED');
    expect(request.message, contains('no media cache'));
  });

  test('a medium with nothing to draw is not a failure', () async {
    final host = _Host(const {'state': 'not_applicable'});
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');

    final request = await gateway.requestMediaWaveform(session, mediaId);

    expect(request.state, ProjectMediaArtifactRequestState.notApplicable);
    expect(request.errorCode, isNull);
  });
}
