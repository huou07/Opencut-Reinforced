import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/export_profile.dart';
import 'package:or_app/project/project_file_picker.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/shell/export_queue.dart';

class _Session implements ProjectSessionHandle {
  _Session(this.name);
  final String name;
}

ProjectReadModel _project(String id) => ProjectReadModel(
  projectId: id,
  projectInstanceId: '$id-instance',
  revision: BigInt.zero,
  name: id,
  dirty: false,
  descriptorPath: '/tmp/$id.orproj',
);

ProjectExportJob _job(String state, {String? failure}) => ProjectExportJob(
  succeeded: state != 'failed',
  errorCode: '',
  message: '',
  jobId: 'job-1',
  state: state,
  progressCompleted: state == 'running' ? BigInt.from(5) : null,
  progressTotal: BigInt.from(10),
  failureMessage: failure,
);

class _FakeGateway implements ProjectGateway {
  final Map<String, String> bySession = {};
  final List<String> started = [];
  final Map<String, String> destinations = {};
  final Map<String, String> profiles = {};
  final Map<String, Completer<void>> gates = {};
  bool failNext = false;

  @override
  Future<ProjectReadModel> summary(ProjectSessionHandle session) async =>
      _project((session as _Session).name);

  @override
  Future<ProjectExportJob> startExport(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String destination, {
    String? quality,
    int? shortSide,
    String? performanceProfile,
    String? preferredH264Encoder,
    String? profile,
    bool? transparentBackground,
    String? reuseFrom,
  }) async {
    final name = (session as _Session).name;
    started.add('$name:$destination');
    destinations[name] = destination;
    profiles[name] = profile ?? '';
    if (failNext) {
      failNext = false;
      return _job('failed', failure: 'Broken destination');
    }
    bySession[name] = 'running';
    final gate = gates[name];
    if (gate != null) {
      // Simulate a job that remains running until the test releases it.
      unawaited(
        gate.future.then((_) {
          bySession[name] = 'succeeded';
        }),
      );
    } else {
      bySession[name] = 'succeeded';
    }
    return _job(bySession[name]!);
  }

  @override
  Future<ProjectExportJob> exportStatus(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String jobId,
  ) async {
    final name = (session as _Session).name;
    final state = bySession[name] ?? 'running';
    return _job(state, failure: state == 'failed' ? 'failed' : null);
  }

  @override
  Future<ProjectExportJob> cancelExport(
    ProjectSessionHandle session,
    ProjectReadModel current,
    String jobId,
  ) async {
    final name = (session as _Session).name;
    bySession[name] = 'cancelled';
    return _job('cancelled');
  }

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

class _FakePicker implements ProjectFilePicker {
  final List<String> published = [];
  final List<String> discarded = [];

  @override
  bool get supportsExport => true;

  @override
  Future<void> publishExportPath(String path) async => published.add(path);

  @override
  Future<void> discardExportPath(String path) async => discarded.add(path);

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

Future<void> _waitFor(bool Function() done) async {
  final deadline = DateTime.now().add(const Duration(seconds: 5));
  while (!done() && DateTime.now().isBefore(deadline)) {
    await Future<void>.delayed(const Duration(milliseconds: 20));
  }
  expect(done(), isTrue, reason: 'condition did not settle in time');
}

void main() {
  test(
    'batch jobs run sequentially and keep each job options and destination',
    () async {
      final gateway = _FakeGateway();
      final picker = _FakePicker();
      final summaries = <String>[];
      final queue = ExportQueueController(
        gateway: gateway,
        picker: picker,
        onProjectSummary: (session, current) => summaries.add(current.name),
      );
      final a = _Session('a');
      final b = _Session('b');
      gateway.gates['a'] = Completer<void>();

      queue.enqueue(
        session: a,
        projectName: 'Project A',
        profile: ExportProfile.webmVp9Opus,
        quality: ExportQuality.speed,
        destination: '/out/a.webm',
        shortSide: 720,
      );
      queue.enqueue(
        session: b,
        projectName: 'Project B',
        profile: ExportProfile.mp4H264Aac,
        quality: ExportQuality.quality,
        destination: '/out/b.mp4',
        shortSide: 1080,
      );

      await _waitFor(() => gateway.started.length == 1);
      expect(gateway.started, ['a:/out/a.webm']);
      expect(queue.jobs[0].status, ExportQueueStatus.running);
      expect(queue.jobs[1].status, ExportQueueStatus.queued);
      // The first job has not finished, so the second must not have started.
      expect(gateway.profiles['a'], ExportProfile.webmVp9Opus.wireName);

      gateway.gates['a']!.complete();
      await _waitFor(() => queue.jobs[1].status == ExportQueueStatus.succeeded);
      expect(gateway.started, ['a:/out/a.webm', 'b:/out/b.mp4']);
      expect(gateway.profiles['b'], ExportProfile.mp4H264Aac.wireName);
      expect(picker.published, ['/out/a.webm', '/out/b.mp4']);
      expect(
        queue.jobs.every((job) => job.status == ExportQueueStatus.succeeded),
        isTrue,
      );
      expect(summaries, ['a', 'b']);
      queue.dispose();
    },
  );

  test('a failed job reports its error and the queue continues', () async {
    final gateway = _FakeGateway()..failNext = true;
    final picker = _FakePicker();
    final queue = ExportQueueController(
      gateway: gateway,
      picker: picker,
      onProjectSummary: (_, _) {},
    );
    queue.enqueue(
      session: _Session('a'),
      projectName: 'A',
      profile: ExportProfile.mp4H264Aac,
      quality: ExportQuality.quality,
      destination: '/out/a.mp4',
    );
    queue.enqueue(
      session: _Session('b'),
      projectName: 'B',
      profile: ExportProfile.mp4H264Aac,
      quality: ExportQuality.quality,
      destination: '/out/b.mp4',
    );
    await _waitFor(() => queue.jobs[1].status == ExportQueueStatus.succeeded);
    expect(queue.jobs[0].status, ExportQueueStatus.failed);
    expect(queue.jobs[0].error, contains('Broken destination'));
    expect(picker.discarded, contains('/out/a.mp4'));
    expect(queue.jobs[1].status, ExportQueueStatus.succeeded);
    queue.dispose();
  });

  test('a queued or running job can be cancelled', () async {
    final gateway = _FakeGateway();
    final picker = _FakePicker();
    final queue = ExportQueueController(
      gateway: gateway,
      picker: picker,
      onProjectSummary: (_, _) {},
    );
    final first = _Session('a');
    gateway.gates['a'] = Completer<void>();
    final jobA = queue.enqueue(
      session: first,
      projectName: 'A',
      profile: ExportProfile.mp4H264Aac,
      quality: ExportQuality.quality,
      destination: '/out/a.mp4',
    );
    final jobB = queue.enqueue(
      session: _Session('b'),
      projectName: 'B',
      profile: ExportProfile.mp4H264Aac,
      quality: ExportQuality.quality,
      destination: '/out/b.mp4',
    );
    await _waitFor(() => gateway.started.length == 1);
    await queue.cancel(jobA.id);
    // The fake reports running until cancelled; cancel() asks the engine.
    await _waitFor(() => jobA.status == ExportQueueStatus.cancelled);
    await queue.cancel(jobB.id);
    expect(jobB.status, ExportQueueStatus.cancelled);
    expect(gateway.started.length, 1);
    queue.dispose();
  });
}
