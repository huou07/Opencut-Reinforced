import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/shell/export_queue.dart';

class _Session implements ProjectSessionHandle {}

ProjectExportQueueItem _item(
  String id,
  String status, {
  int current = 0,
  int total = 10,
  int position = 0,
}) => ProjectExportQueueItem(
  jobId: id,
  projectId: 'project-a',
  projectInstanceId: 'instance-a',
  projectName: 'Project A',
  sequenceName: 'Main timeline',
  projectRevision: BigInt.zero,
  profile: 'mp4_h264_aac',
  quality: 'quality',
  resolution: '1920x1080',
  fps: '30/1',
  outputPath: '/out/$id.mp4',
  status: status,
  currentFrame: BigInt.from(current),
  totalFrames: BigInt.from(total),
  positionInQueue: position,
);

class _FakeGateway implements ProjectGateway {
  ProjectExportQueueSnapshot snapshot = ProjectExportQueueSnapshot(
    running: _item('job-1', 'running', current: 3, total: 10),
    waiting: [
      _item('job-2', 'waiting', total: 10, position: 1),
      _item('job-3', 'waiting', total: 10, position: 2),
    ],
    history: [_item('job-0', 'succeeded', current: 10, total: 10)],
  );
  final List<(String, int)> reorders = [];
  final List<String> cancels = [];
  final List<String> clears = [];

  @override
  Future<ProjectExportQueueSnapshot> exportQueueSnapshot(
    ProjectSessionHandle session,
  ) async => snapshot;

  @override
  Future<ProjectExportQueueResult> reorderExportQueue(
    ProjectSessionHandle session,
    String jobId,
    int newWaitingIndex,
  ) async {
    reorders.add((jobId, newWaitingIndex));
    final waiting = [...snapshot.waiting];
    final old = waiting.indexWhere((item) => item.jobId == jobId);
    if (old < 0) {
      return ProjectExportQueueResult(
        succeeded: false,
        errorCode: 'EXPORT_JOB_NOT_WAITING',
        message: 'not waiting',
        snapshot: snapshot,
      );
    }
    final item = waiting.removeAt(old);
    waiting.insert(
      newWaitingIndex.clamp(0, waiting.length),
      ProjectExportQueueItem(
        jobId: item.jobId,
        projectId: item.projectId,
        projectInstanceId: item.projectInstanceId,
        projectName: item.projectName,
        sequenceName: item.sequenceName,
        projectRevision: item.projectRevision,
        profile: item.profile,
        quality: item.quality,
        resolution: item.resolution,
        fps: item.fps,
        outputPath: item.outputPath,
        status: item.status,
        currentFrame: item.currentFrame,
        totalFrames: item.totalFrames,
        positionInQueue: newWaitingIndex + 1,
      ),
    );
    snapshot = ProjectExportQueueSnapshot(
      running: snapshot.running,
      waiting: waiting,
      history: snapshot.history,
    );
    return ProjectExportQueueResult(
      succeeded: true,
      errorCode: '',
      message: 'reordered',
      snapshot: snapshot,
    );
  }

  @override
  Future<ProjectExportQueueResult> cancelExportQueue(
    ProjectSessionHandle session,
    String jobId,
  ) async {
    cancels.add(jobId);
    if (snapshot.running?.jobId == jobId) {
      snapshot = ProjectExportQueueSnapshot(
        waiting: snapshot.waiting,
        history: snapshot.history,
      );
    } else {
      final waiting = [
        for (final item in snapshot.waiting)
          if (item.jobId != jobId) item,
      ];
      snapshot = ProjectExportQueueSnapshot(
        running: snapshot.running,
        waiting: waiting,
        history: snapshot.history,
      );
    }
    return ProjectExportQueueResult(
      succeeded: true,
      errorCode: '',
      message: 'cancelled',
      snapshot: snapshot,
    );
  }

  @override
  Future<ProjectExportQueueSnapshot> clearFinishedExportQueue(
    ProjectSessionHandle session,
  ) async {
    clears.add('clear');
    snapshot = ProjectExportQueueSnapshot(
      running: snapshot.running,
      waiting: snapshot.waiting,
    );
    return snapshot;
  }

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

void main() {
  test(
    'controller mirrors host snapshots and forwards queue actions',
    () async {
      final gateway = _FakeGateway();
      final session = _Session();
      final queue = ExportQueueController(
        gateway: gateway,
        sessionProvider: () => session,
      );
      await queue.refresh();
      expect(queue.snapshot.running?.progressLabel, '3/10');
      expect(queue.snapshot.waiting.map((item) => item.jobId), [
        'job-2',
        'job-3',
      ]);
      expect(queue.snapshot.history.single.status, 'succeeded');

      final reordered = await queue.reorder('job-3', 0);
      expect(reordered?.succeeded, isTrue);
      expect(gateway.reorders.single, ('job-3', 0));
      expect(queue.snapshot.waiting.first.jobId, 'job-3');

      final cancelled = await queue.cancel('job-2');
      expect(cancelled?.succeeded, isTrue);
      expect(gateway.cancels.single, 'job-2');
      expect(queue.snapshot.waiting.map((item) => item.jobId), ['job-3']);

      await queue.clearFinished();
      expect(queue.snapshot.history, isEmpty);
      expect(queue.hasActive, isTrue);
      queue.dispose();
    },
  );
}
