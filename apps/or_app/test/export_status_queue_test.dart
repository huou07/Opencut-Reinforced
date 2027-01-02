import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/design/or_colors.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/shell/app_top_bar.dart';
import 'package:or_app/shell/export_status_queue.dart';

ProjectExportQueueItem _item(
  String id,
  String status, {
  String project = 'Project A',
  String profile = 'mp4_h264_aac',
  int current = 0,
  int total = 300,
  int position = 0,
  double? fpsNow,
}) => ProjectExportQueueItem(
  jobId: id,
  projectId: 'project-$project',
  projectInstanceId: 'instance-$project',
  projectName: project,
  sequenceName: 'Main timeline',
  projectRevision: BigInt.one,
  profile: profile,
  quality: 'quality',
  resolution: '1920x1080',
  fps: '30/1',
  outputPath: '/out/$id.mp4',
  status: status,
  currentFrame: BigInt.from(current),
  totalFrames: BigInt.from(total),
  positionInQueue: position,
  errorMessage: status == 'failed' ? 'Encoder failed' : null,
  fpsNow: fpsNow,
);

Widget _topBar({
  required ProjectExportQueueSnapshot snapshot,
  required VoidCallback onExport,
  required VoidCallback onQueue,
  bool compact = true,
}) => MaterialApp(
  home: Scaffold(
    body: AppTopBar(
      title: 'Export project',
      compact: compact,
      onOpenCommandPalette: () {},
      onHome: () {},
      onExport: onExport,
      exportQueue: ValueNotifier(snapshot),
      onOpenExportQueue: onQueue,
      exportProgress: null,
    ),
  ),
);

void main() {
  testWidgets('main Export button stays Export while a job is running', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.reset);
    var exportTaps = 0;
    var queueTaps = 0;
    final snapshot = ProjectExportQueueSnapshot(
      running: _item('run-1', 'running', current: 120, total: 300),
      waiting: [
        _item('wait-1', 'waiting', project: 'Project B', position: 1),
        _item('wait-2', 'waiting', project: 'Project C', position: 2),
      ],
    );
    await tester.pumpWidget(
      _topBar(
        snapshot: snapshot,
        onExport: () => exportTaps++,
        onQueue: () => queueTaps++,
      ),
    );
    expect(find.byKey(const ValueKey('export-project')), findsOneWidget);
    expect(find.byKey(const ValueKey('cancel-export')), findsNothing);
    expect(find.byKey(const ValueKey('export-queue-button')), findsOneWidget);
    expect(
      find.byKey(const ValueKey('export-queue-progress-label')),
      findsOneWidget,
    );
    expect(find.text('120/300'), findsOneWidget);
    expect(find.text('+2'), findsOneWidget);
    final label = tester.widget<Text>(
      find.byKey(const ValueKey('export-queue-progress-label')),
    );
    expect(label.style?.color, OrColors.exportProgress);
    expect(
      label.style?.fontFeatures,
      contains(const FontFeature.tabularFigures()),
    );

    await tester.tap(find.byKey(const ValueKey('export-project')));
    expect(
      exportTaps,
      1,
      reason: 'the main Export button always opens the dialog',
    );
    await tester.tap(find.byKey(const ValueKey('export-queue-button')));
    expect(queueTaps, 1);
    expect(tester.takeException(), isNull);
  });

  testWidgets('mobile 390 top bar does not overflow idle or active', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      _topBar(
        snapshot: const ProjectExportQueueSnapshot(),
        onExport: () {},
        onQueue: () {},
      ),
    );
    expect(find.byKey(const ValueKey('export-queue-button')), findsOneWidget);
    expect(find.byKey(const ValueKey('export-project')), findsOneWidget);
    expect(tester.takeException(), isNull);

    await tester.pumpWidget(
      _topBar(
        snapshot: ProjectExportQueueSnapshot(
          running: _item('run-1', 'running', current: 3, total: 300),
          waiting: [
            _item('wait-1', 'waiting', position: 1),
            _item('wait-2', 'waiting', position: 2),
            _item('wait-3', 'waiting', position: 3),
          ],
        ),
        onExport: () {},
        onQueue: () {},
      ),
    );
    expect(find.text('3/300'), findsOneWidget);
    expect(find.text('+3'), findsOneWidget);
    expect(find.byKey(const ValueKey('cancel-export')), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'queue panel shows Running, Waiting, Finished and reorder/cancel controls',
    (tester) async {
      tester.view.physicalSize = const Size(390, 844);
      tester.view.devicePixelRatio = 1.0;
      addTearDown(tester.view.reset);
      final queue = ValueNotifier<ProjectExportQueueSnapshot>(
        ProjectExportQueueSnapshot(
          running: _item('run-1', 'running', current: 120, total: 300),
          waiting: [
            _item('wait-1', 'waiting', position: 1),
            _item('wait-2', 'waiting', project: 'Project B', position: 2),
            _item('wait-3', 'waiting', project: 'Project C', position: 3),
          ],
          history: [
            _item(
              'done-1',
              'succeeded',
              project: 'Project D',
              current: 300,
              total: 300,
            ),
            _item(
              'fail-1',
              'failed',
              project: 'Project E',
              current: 10,
              total: 300,
            ),
          ],
        ),
      );
      addTearDown(queue.dispose);
      final cancelled = <String>[];
      final reordered = <(String, int)>[];
      var cleared = 0;
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: SizedBox(
              width: 390,
              height: 760,
              child: ExportStatusQueuePanel(
                queue: queue,
                onCancel: (id) async => cancelled.add(id),
                onReorder: (id, index) async => reordered.add((id, index)),
                onClearFinished: () async => cleared++,
                onClose: () {},
              ),
            ),
          ),
        ),
      );
      expect(
        find.byKey(const ValueKey('export-queue-running')),
        findsOneWidget,
      );
      expect(
        find.byKey(const ValueKey('export-queue-waiting')),
        findsOneWidget,
      );
      expect(
        find.byKey(const ValueKey('export-queue-finished')),
        findsOneWidget,
      );
      expect(find.text('120/300'), findsOneWidget);
      final progress = tester.widget<Text>(
        find.byKey(const ValueKey('export-queue-running-progress')),
      );
      expect(
        progress.style?.fontFeatures,
        contains(const FontFeature.tabularFigures()),
      );
      expect(find.text('Completed'), findsOneWidget);
      expect(find.textContaining('Failed'), findsOneWidget);

      // Reorder buttons: up disabled at first, down disabled at last.
      final wait1Up = tester.widget<IconButton>(
        find.byKey(const ValueKey('export-queue-move-up-wait-1')),
      );
      expect(wait1Up.onPressed, isNull);
      final wait3Down = tester.widget<IconButton>(
        find.byKey(const ValueKey('export-queue-move-down-wait-3')),
      );
      expect(wait3Down.onPressed, isNull);
      await tester.tap(
        find.byKey(const ValueKey('export-queue-move-up-wait-2')),
      );
      await tester.pump();
      expect(reordered.single, ('wait-2', 0));
      await tester.tap(
        find.byKey(const ValueKey('export-queue-move-down-wait-1')),
      );
      await tester.pump();
      expect(reordered.last, ('wait-1', 1));

      await tester.tap(
        find.byKey(const ValueKey('export-queue-cancel-running')),
      );
      await tester.pump();
      expect(cancelled, ['run-1']);
      await tester.tap(
        find.byKey(const ValueKey('export-queue-cancel-wait-1')),
      );
      await tester.pump();
      expect(cancelled.last, 'wait-1');
      await tester.tap(
        find.byKey(const ValueKey('export-queue-clear-finished')),
      );
      await tester.pump();
      expect(cleared, 1);
      // The panel fits at phone width without overflow.
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('queue rows summarise per-job export snapshot fields', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.reset);
    final item = ProjectExportQueueItem(
      jobId: 'snap-1',
      projectId: 'p',
      projectInstanceId: 'i',
      projectName: 'Snapshot project',
      sequenceName: 'Main timeline',
      projectRevision: BigInt.one,
      profile: 'mp4_h265_aac',
      quality: 'master',
      resolution: '7680x4320',
      fps: '60/1',
      outputPath: '/out/snap.mp4',
      status: 'running',
      currentFrame: BigInt.from(10),
      totalFrames: BigInt.from(60),
      positionInQueue: 0,
      codec: 'HEVC',
      videoQuality: 'master',
      width: 7680,
      height: 4320,
      fpsNumerator: 60,
      fpsDenominator: 1,
      bitDepth: 10,
      audioCodec: 'aac',
      audioBitrateBps: 320000,
      audioSampleRate: 96000,
      audioBitDepth: '16',
      audioChannels: 2,
    );
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: ExportStatusQueuePanel(
            queue: ValueNotifier(ProjectExportQueueSnapshot(running: item)),
            onCancel: (_) async {},
            onReorder: (_, _) async {},
            onClearFinished: () async {},
            onClose: () {},
          ),
        ),
      ),
    );
    expect(find.textContaining('60 fps'), findsOneWidget);
    expect(find.textContaining('7680×4320'), findsOneWidget);
    expect(find.textContaining('10-bit'), findsOneWidget);
    expect(find.textContaining('aac 320 kbps'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('the running queue row shows the measured export fps', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1.0;
    addTearDown(tester.view.reset);
    final queue = ValueNotifier<ProjectExportQueueSnapshot>(
      ProjectExportQueueSnapshot(
        running: _item(
          'run-1',
          'running',
          current: 120,
          total: 300,
          fpsNow: 42.5,
        ),
      ),
    );
    addTearDown(queue.dispose);
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: SizedBox(
            width: 390,
            height: 760,
            child: ExportStatusQueuePanel(
              queue: queue,
              onCancel: (id) async {},
              onReorder: (id, index) async {},
              onClearFinished: () async {},
              onClose: () {},
            ),
          ),
        ),
      ),
    );
    expect(find.text('120/300 · 42.5 fps'), findsOneWidget);

    // A job with no measured rate keeps the compact count only.
    queue.value = ProjectExportQueueSnapshot(
      running: _item('run-1', 'running', current: 120, total: 300),
    );
    await tester.pump();
    final label = tester.widget<Text>(
      find.byKey(const ValueKey('export-queue-running-progress')),
    );
    expect(label.data, '120/300');
  });
}
