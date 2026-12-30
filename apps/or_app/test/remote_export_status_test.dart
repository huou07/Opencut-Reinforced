// Export is the host's job, so the page can only ask about it.
//
// `POST /api/export/status` and `POST /api/export/cancel` carry the application request
// shape the whole surface already speaks — `{"kind": "export", "request": {"operation":
// …, "request": {…}}}` — which is `ApplicationResponse`/`ExportRequest`'s own serde tag
// (`crates/or_core/src/application/types.rs:3303`, tag `operation`, content `request`).
// These lanes pin that body, the decode of the job block, and that a refusal which never
// started a job still answers with its own code and sentence.
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/remote_project_gateway.dart';

class _Host implements RemoteProjectTransport {
  _Host({this.answer, this.bound});

  final Map<String, Object?>? answer;
  final Map<String, Object?>? bound;
  final List<Map<String, Object?>> posts = [];
  final List<String> paths = [];

  @override
  Future<Map<String, Object?>> get(String path) async {
    if (path.startsWith('/api/export/size-bound')) {
      paths.add(path);
      return bound ?? const {'bound': 148000000};
    }
    if (path.startsWith('/api/export/queue')) {
      paths.add(path);
      return answer ??
          const {
            'running': null,
            'waiting': <Object?>[],
            'history': <Object?>[],
          };
    }
    return const {
      'project_id': 'a7f1',
      'project_instance_id': 'b8e2',
      'project_revision': 7,
      'name': 'Fixture',
      'dirty': false,
    };
  }

  @override
  Future<Map<String, Object?>> post(
    String path,
    Map<String, Object?> body,
  ) async {
    paths.add(path);
    posts.add(Map<String, Object?>.from(body));
    return answer ??
        const {
          'kind': 'export',
          'result': {
            'succeeded': true,
            'error_code': '',
            'message': 'rendering',
            'job': {
              'id': 'job-4',
              'state': 'running',
              'progress': {'completed': 12, 'total': 90},
              'detail': 'h264_videotoolbox',
              'failure_message': null,
            },
          },
        };
  }

  @override
  Stream<Map<String, Object?>> events() =>
      const Stream<Map<String, Object?>>.empty();
}

void main() {
  test('a status ask is the application request shape', () async {
    final host = _Host();
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);

    final job = await gateway.exportStatus(session, current, 'job-4');

    expect(host.paths, ['/api/export/status']);
    expect(host.posts.single, {
      'kind': 'export',
      'request': {
        'operation': 'status',
        'request': {
          'project_id': 'a7f1',
          'project_instance_id': 'b8e2',
          'job_id': 'job-4',
        },
      },
    });
    expect(job.succeeded, isTrue);
    expect(job.jobId, 'job-4');
    expect(job.state, 'running');
    expect(job.progressCompleted, BigInt.from(12));
    expect(job.progressTotal, BigInt.from(90));
    expect(job.detail, 'h264_videotoolbox');
    expect(job.failureMessage, isNull);
    expect(
      job.isActive,
      isTrue,
      reason: 'a running job is one to keep asking about',
    );
  });

  test('a cancel asks on its own route', () async {
    final host = _Host(
      answer: const {
        'kind': 'export',
        'result': {
          'succeeded': true,
          'error_code': '',
          'message': 'stopped',
          'job': {'id': 'job-4', 'state': 'cancelled'},
        },
      },
    );
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);

    final job = await gateway.cancelExport(session, current, 'job-4');

    expect(host.paths, ['/api/export/cancel']);
    expect(
      (host.posts.single['request']! as Map<String, Object?>)['operation'],
      'cancel',
    );
    expect(job.state, 'cancelled');
    expect(job.isActive, isFalse);
    expect(job.progressCompleted, isNull);
  });

  test('a refusal that never started a job keeps its own code', () async {
    final host = _Host(
      answer: const {
        'kind': 'export',
        'result': {
          'succeeded': false,
          'error_code': 'EXPORT_DESTINATION_UNAVAILABLE',
          'message': 'the folder is not there',
          'job': null,
        },
      },
    );
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);

    final job = await gateway.exportStatus(session, current, 'job-4');

    expect(job.succeeded, isFalse);
    expect(job.errorCode, 'EXPORT_DESTINATION_UNAVAILABLE');
    expect(job.message, 'the folder is not there');
    expect(job.jobId, '', reason: 'no job started, so there is no id to show');
    expect(job.state, '');
    expect(job.isActive, isFalse);
  });

  test('a status answer carries the measured export rate', () async {
    final host = _Host(
      answer: const {
        'kind': 'export',
        'result': {
          'succeeded': true,
          'error_code': '',
          'message': 'rendering',
          'job': {
            'id': 'job-4',
            'state': 'running',
            'progress': {'completed': 42, 'total': 300, 'fps': 42.5},
            'detail': null,
            'failure_message': null,
          },
        },
      },
    );
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');
    final current = await gateway.summary(session);

    final job = await gateway.exportStatus(session, current, 'job-4');
    expect(job.progressFps, 42.5);

    // A host that has not measured a rate yet sends no number; the job reads
    // as having no rate rather than a second-hand zero.
    final withoutRate = _Host(
      answer: const {
        'kind': 'export',
        'result': {
          'succeeded': true,
          'error_code': '',
          'message': 'rendering',
          'job': {
            'id': 'job-4',
            'state': 'running',
            'progress': {'completed': 0, 'total': 300},
          },
        },
      },
    );
    final gateway2 = RemoteProjectGateway(transport: withoutRate);
    final session2 = await gateway2.openProject('');
    final current2 = await gateway2.summary(session2);
    final job2 = await gateway2.exportStatus(session2, current2, 'job-4');
    expect(job2.progressFps, isNull);
  });

  test('a queue snapshot carries the running job\'s measured rate', () async {
    final host = _Host(
      answer: const {
        'running': {
          'job_id': 'job-4',
          'project_id': 'a7f1',
          'project_instance_id': 'b8e2',
          'project_name': 'Fixture',
          'sequence_name': 'Main',
          'project_revision': 7,
          'profile': 'mp4',
          'quality': 'quality',
          'resolution': '1920x1080',
          'fps': '30/1',
          'output_path': '/tmp/out.mp4',
          'status': 'running',
          'current_frame': 42,
          'total_frames': 300,
          'position_in_queue': 0,
          'fps_now': 42.5,
        },
        'waiting': <Object?>[],
        'history': <Object?>[],
      },
    );
    final gateway = RemoteProjectGateway(transport: host);
    final session = await gateway.openProject('');

    final snapshot = await gateway.exportQueueSnapshot(session);
    expect(snapshot.running?.fpsNow, 42.5);
    expect(snapshot.running?.progressLabel, '42/300 · 42.5 fps');
  });

  test('a size bound asks the host for its own arithmetic', () async {
    final host = _Host();
    final gateway = RemoteProjectGateway(transport: host);

    final bound = await gateway.exportSizeBound(
      profile: 'mp4',
      width: 1920,
      height: 1080,
      quality: 'quality',
      frames: BigInt.from(30),
      frameRateNumerator: BigInt.from(30),
      frameRateDenominator: BigInt.one,
    );

    expect(
      host.paths.single,
      '/api/export/size-bound?profile=mp4&width=1920&height=1080&quality=quality'
      '&frames=30&frame_rate_numerator=30&frame_rate_denominator=1',
    );
    expect(bound, BigInt.from(148000000));
  });

  test('a shape that cannot be bounded answers null, not zero', () async {
    final host = _Host(bound: const {'bound': null});
    final gateway = RemoteProjectGateway(transport: host);

    expect(
      await gateway.exportSizeBound(
        profile: 'png',
        width: 32,
        height: 24,
        quality: 'quality',
        frames: BigInt.zero,
        frameRateNumerator: BigInt.from(30),
        frameRateDenominator: BigInt.one,
      ),
      isNull,
    );
  });

  test('a name nobody publishes is the host\'s refusal', () async {
    final host = _Host(
      bound: const {
        'code': 'WEB_INVALID_PROFILE',
        'message': 'profile must be one of mp4, webm, ffv1, wav or png',
      },
    );
    final gateway = RemoteProjectGateway(transport: host);

    await expectLater(
      () => gateway.exportSizeBound(
        profile: 'prores',
        width: 32,
        height: 24,
        quality: 'quality',
        frames: BigInt.from(30),
        frameRateNumerator: BigInt.from(30),
        frameRateDenominator: BigInt.one,
      ),
      throwsA(
        isA<Object>().having(
          (error) => error.toString(),
          'message',
          contains('WEB_INVALID_PROFILE'),
        ),
      ),
    );
  });
}
