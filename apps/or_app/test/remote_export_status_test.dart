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
  _Host({this.answer});

  final Map<String, Object?>? answer;
  final List<Map<String, Object?>> posts = [];
  final List<String> paths = [];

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
}
