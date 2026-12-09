// What the browser sends, pinned to what the host already answers.
//
// The shapes here are not invented: they are the envelopes a hand-issued request
// produced against the running surface on 2026-12-09
// (`{"kind":"query","request":{"query_id":"project.summary",...}}` →
// `{"kind":"query","result":{"project_revision":6,...}}` and
// `{"kind":"command","request":{...,"expected_project_revision":6,...}}` →
// `{"kind":"command","result":{"before_revision":6,"after_revision":7,...}}`).
// A change to either side breaks this lane before it breaks a browser.
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/project/remote_project_gateway.dart';

class _RecordingTransport implements RemoteProjectTransport {
  _RecordingTransport(this.answers);

  final Map<String, Map<String, Object?>> answers;
  final List<(String, Map<String, Object?>)> sent = [];
  Object? failure;

  @override
  Future<Map<String, Object?>> post(
    String path,
    Map<String, Object?> body,
  ) async {
    sent.add((path, body));
    final error = failure;
    if (error != null) throw error;
    return answers[path] ?? const {};
  }

  @override
  Future<Map<String, Object?>> get(String path) async {
    sent.add((path, const {}));
    final error = failure;
    if (error != null) throw error;
    return answers[path] ?? const {};
  }

  @override
  Stream<Map<String, Object?>> events() =>
      const Stream<Map<String, Object?>>.empty();
}

RemoteProjectGateway _gateway(
  _RecordingTransport transport, {
  int revision = 6,
}) => RemoteProjectGateway(
  transport: transport,
  projectId: 'fa7f6d7a-0000-4000-8000-000000000001',
  projectInstanceId: '2c8b9d68-0000-4000-8000-000000000002',
  revision: revision,
);

void main() {
  test('a query carries the envelope the core deserialises', () async {
    final transport = _RecordingTransport({
      '/api/query': {
        'kind': 'query',
        'result': {'query_id': 'project.summary', 'project_revision': 6},
      },
    });
    final result = await _gateway(transport).query('project.summary');

    expect(result['project_revision'], 6);
    expect(transport.sent.single.$1, '/api/query');
    expect(transport.sent.single.$2, {
      'kind': 'query',
      'request': {
        'query_id': 'project.summary',
        'schema_version': 1,
        'project_id': 'fa7f6d7a-0000-4000-8000-000000000001',
        'project_instance_id': '2c8b9d68-0000-4000-8000-000000000002',
        'arguments': <String, Object?>{},
      },
    });
  });

  test(
    'a command is written against the revision the last answer reported',
    () async {
      final transport = _RecordingTransport({
        '/api/command': {
          'kind': 'command',
          'result': {
            'before_revision': 6,
            'after_revision': 7,
            'changed': true,
          },
        },
        '/api/query': {
          'kind': 'query',
          'result': {'project_revision': 7},
        },
      });
      final gateway = _gateway(transport);

      await gateway.command('timeline.track.add', {
        'track_id': 't1',
        'kind': 'audio',
      }, schemaVersion: 2);
      expect(
        gateway.revision,
        7,
        reason: 'the answer says which revision it produced',
      );

      await gateway.query('project.summary');
      expect(
        transport.sent.first.$2['request'],
        {
          'command_id': 'timeline.track.add',
          'schema_version': 2,
          'project_id': 'fa7f6d7a-0000-4000-8000-000000000001',
          'project_instance_id': '2c8b9d68-0000-4000-8000-000000000002',
          'expected_project_revision': 6,
          'arguments': {'track_id': 't1', 'kind': 'audio'},
        },
        reason: 'the first command uses the revision the browser attached with',
      );
    },
  );

  test(
    'a refusal from the host arrives as its own code and sentence',
    () async {
      final transport = _RecordingTransport({
        '/api/command': {
          'kind': 'error',
          'code': 'STALE_REVISION',
          'message': 'the project has moved to revision 9',
        },
      });
      await expectLater(
        _gateway(transport)
            .command('timeline.track.add', const {}, schemaVersion: 2),
        throwsA(
          isA<ProjectGatewayException>()
              .having((e) => e.code, 'code', 'STALE_REVISION')
              .having(
                (e) => e.message,
                'message',
                'the project has moved to revision 9',
              ),
        ),
      );
    },
  );

  test(
    'the handshake points the gateway at the project the host has open',
    () async {
      final transport = _RecordingTransport({
        '/api/session': {
          'project_id': 'fa7f6d7a-0000-4000-8000-000000000001',
          'project_instance_id': '2c8b9d68-0000-4000-8000-000000000002',
          'project_revision': 11,
          'name': 'Demo',
        },
      });
      final gateway = await attachToHostSurface(transport);

      expect(gateway.projectId, 'fa7f6d7a-0000-4000-8000-000000000001');
      expect(gateway.projectInstanceId, '2c8b9d68-0000-4000-8000-000000000002');
      expect(
        gateway.revision,
        11,
        reason: 'the first command must not be stale',
      );
      expect(transport.sent.single.$1, '/api/session');
    },
  );

  test('a host that cannot describe its project is not attached to', () async {
    final transport = _RecordingTransport({
      '/api/session': {'name': 'Demo'},
    });
    await expectLater(
      attachToHostSurface(transport),
      throwsA(
        isA<ProjectGatewayException>().having(
          (e) => e.code,
          'code',
          'WEB_SESSION_UNREADABLE',
        ),
      ),
    );
  });

  test('opening attaches to the project the host already has open', () async {
    final transport = _RecordingTransport({
      '/api/session': {
        'project_id': 'fa7f6d7a-0000-4000-8000-000000000001',
        'project_instance_id': '2c8b9d68-0000-4000-8000-000000000002',
        'project_revision': 6,
        'name': 'Demo',
        'dirty': true,
      },
    });
    final gateway = RemoteProjectGateway(transport: transport);

    final session = await gateway.openProject('/home/somebody/demo.orproj');
    expect(session, isA<RemoteProjectSession>());
    final summary = await gateway.summary(session);

    expect(summary.projectId, 'fa7f6d7a-0000-4000-8000-000000000001');
    expect(summary.name, 'Demo');
    expect(summary.dirty, isTrue);
    expect(summary.revision, BigInt.from(6));
    expect(
      summary.descriptorPath,
      isEmpty,
      reason: 'the host owns the path; a browser cannot open one of its own',
    );
    expect(transport.sent.map((entry) => entry.$1), ['/api/session']);
  });

  test('ten calls that arrive together attach once', () async {
    final transport = _RecordingTransport({
      '/api/session': {
        'project_id': 'fa7f6d7a-0000-4000-8000-000000000001',
        'project_instance_id': '2c8b9d68-0000-4000-8000-000000000002',
        'project_revision': 3,
      },
      '/api/query': {
        'kind': 'query',
        'result': {'project_revision': 3},
      },
    });
    final gateway = RemoteProjectGateway(transport: transport);

    await Future.wait([
      for (var index = 0; index < 10; index++) gateway.query('project.summary'),
    ]);
    expect(
      transport.sent.where((entry) => entry.$1 == '/api/session'),
      hasLength(1),
      reason: 'a handshake per call would be ten round trips for one answer',
    );
  });

  test('a failed attach is tried again rather than remembered', () async {
    final transport = _RecordingTransport({
      '/api/session': {
        'project_id': 'fa7f6d7a-0000-4000-8000-000000000001',
        'project_instance_id': '2c8b9d68-0000-4000-8000-000000000002',
        'project_revision': 3,
      },
    });
    final gateway = RemoteProjectGateway(transport: transport);
    transport.failure = const ProjectGatewayException(
      'WEB_HTTP_503',
      'starting',
    );

    await expectLater(
      gateway.ensureAttached(),
      throwsA(isA<ProjectGatewayException>()),
    );
    transport.failure = null;
    await gateway.ensureAttached();
    expect(gateway.attached, isTrue);
  });

  test(
    'a save reports the revision it produced and the model behind it',
    () async {
      final transport = _RecordingTransport({
        '/api/session': {
          'project_id': 'fa7f6d7a-0000-4000-8000-000000000001',
          'project_instance_id': '2c8b9d68-0000-4000-8000-000000000002',
          'project_revision': 6,
          'name': 'Demo',
          'dirty': true,
        },
        '/api/save': {'status': 'saved', 'project_revision': 7},
      });
      final gateway = RemoteProjectGateway(transport: transport);
      final session = await gateway.openProject('/home/somebody/demo.orproj');

      final saved = await gateway.save(session);
      expect(saved.succeeded, isTrue);
      expect(
        gateway.revision,
        7,
        reason: 'the save moved the revision the next command uses',
      );
      expect(saved.view?.revision, BigInt.from(7));
      expect(
        transport.sent.map((entry) => entry.$1),
        ['/api/session', '/api/save'],
        reason:
            'the summary comes from the handshake, so a save is one round trip',
      );
      expect(
        saved.view?.dirty,
        isFalse,
        reason: 'a save is what clears the flag',
      );
    },
  );

  test('a refused save keeps the host\'s code and sentence', () async {
    final transport = _RecordingTransport({
      '/api/session': {
        'project_id': 'fa7f6d7a-0000-4000-8000-000000000001',
        'project_instance_id': '2c8b9d68-0000-4000-8000-000000000002',
        'project_revision': 6,
      },
      '/api/save': {
        'code': 'PROJECT_READ_ONLY',
        'message': 'the file is read-only',
      },
    });
    final gateway = RemoteProjectGateway(transport: transport);
    final session = await gateway.openProject('');

    final saved = await gateway.save(session);
    expect(saved.succeeded, isFalse);
    expect(saved.errorCode, 'PROJECT_READ_ONLY');
    expect(saved.message, 'the file is read-only');
  });

  test('a checkpoint reports whether anything was written', () async {
    final transport = _RecordingTransport({
      '/api/session': {
        'project_id': 'fa7f6d7a-0000-4000-8000-000000000001',
        'project_instance_id': '2c8b9d68-0000-4000-8000-000000000002',
        'project_revision': 6,
        'dirty': true,
      },
      '/api/checkpoint': {'written': true, 'dirty': false},
    });
    final gateway = RemoteProjectGateway(transport: transport);
    final session = await gateway.openProject('');

    final checkpoint = await gateway.autosaveCheckpoint(session);
    expect(checkpoint.succeeded, isTrue);
    expect(gateway.dirty, isFalse);
  });

  test(
    'a method that is not routed to the host says which document says why',
    () async {
      final gateway = _gateway(_RecordingTransport(const {}));
      expect(
        () => gateway.importMedia(
          _Session(),
          ProjectReadModel(
            projectId: 'a7f1',
            projectInstanceId: 'b8e2',
            revision: BigInt.one,
            name: 'One',
            dirty: false,
            descriptorPath: '',
          ),
          '/home/somebody/clip.mp4',
        ),
        throwsA(
          isA<UnsupportedError>().having(
            (e) => e.message,
            'message',
            allOf(
              contains('importMedia'),
              contains('remote-web-shares-the-window'),
            ),
          ),
        ),
      );
    },
  );
}

class _Session implements ProjectSessionHandle {}
