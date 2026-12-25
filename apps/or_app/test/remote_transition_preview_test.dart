// A join drawn over the clip's own footage, from the host's own renderer.
//
// The window's transition picker draws each join over the picture it will cover;
// the page asks `/api/preview/transition` and gets the same PNG, or a refusal the
// picker reads as "no picture for this join" rather than as a failed dialog.
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart'
    show ProjectGatewayException, ProjectReadModel;
import 'package:or_app/project/remote_project_gateway.dart';

class _JsonOnly implements RemoteProjectTransport {
  @override
  Future<Map<String, Object?>> get(String path) async => {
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
  ) async => const {};

  @override
  Stream<Map<String, Object?>> events() => const Stream.empty();
}

class _Pictures extends _JsonOnly implements RemoteBinaryTransport {
  _Pictures({this.refusal});

  final ProjectGatewayException? refusal;
  final List<String> asked = [];

  @override
  Future<Uint8List> getBytes(String path) async {
    asked.add(path);
    final refusal = this.refusal;
    if (refusal != null) throw refusal;
    return Uint8List.fromList(const [0x89, 0x50, 0x4e, 0x47]);
  }
}

ProjectReadModel _current() => ProjectReadModel(
  projectId: 'a7f1',
  projectInstanceId: 'b8e2',
  revision: BigInt.from(7),
  name: 'Fixture',
  dirty: false,
  descriptorPath: '',
);

void main() {
  test(
    'the join asks for the clip, the kind and the box it has room for',
    () async {
      final host = _Pictures();
      final gateway = RemoteProjectGateway(transport: host);
      final session = await gateway.openProject('');

      final png = await gateway.previewClipTransition(
        session,
        _current(),
        trackId: 'track-1',
        clipId: 'clip-2',
        kind: 'dissolve',
        progressBasisPoints: 2500,
      );

      expect(png, isNotNull);
      final asked = host.asked.single;
      expect(asked, startsWith('/api/preview/transition?'));
      expect(asked, contains('track_id=track-1'));
      expect(asked, contains('clip_id=clip-2'));
      expect(asked, contains('kind=dissolve'));
      expect(asked, contains('progress_basis_points=2500'));
      expect(asked, contains('width=192'));
      expect(asked, contains('height=108'));
    },
  );

  test(
    'a join the renderer refuses is no picture, not a broken picker',
    () async {
      final host = _Pictures(
        refusal: const ProjectGatewayException(
          'WEB_HTTP_409',
          'the host refused /api/preview/transition',
        ),
      );
      final gateway = RemoteProjectGateway(transport: host);
      final session = await gateway.openProject('');

      final png = await gateway.previewClipTransition(
        session,
        _current(),
        trackId: 'track-1',
        clipId: 'clip-2',
        kind: 'whip_pan',
        progressBasisPoints: 5000,
        width: 320,
        height: 180,
      );

      expect(png, isNull);
      expect(host.asked.single, contains('width=320'));
    },
  );
}
