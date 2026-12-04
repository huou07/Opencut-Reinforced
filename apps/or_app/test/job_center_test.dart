import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/shell/export_flow.dart';
import 'package:or_app/shell/job_center.dart';

OrJobEntry _job({
  String id = 'episode-01',
  String project = 'Episode 01',
  String kind = 'Export',
  String state = 'running',
  BigInt? completed,
  BigInt? total,
  String? detail,
  String? failureMessage,
}) {
  return OrJobEntry(
    projectId: id,
    projectName: project,
    kind: kind,
    state: state,
    completed: completed,
    total: total,
    detail: detail,
    failureMessage: failureMessage,
  );
}

Future<void> _mount(
  WidgetTester tester,
  List<OrJobEntry> jobs, {
  void Function(OrJobEntry job)? onCancel,
  VoidCallback? onRefresh,
}) async {
  await tester.pumpWidget(
    MaterialApp(
      home: Scaffold(
        body: JobCenterDialog(
          jobs: jobs,
          onCancel: onCancel,
          onRefresh: onRefresh,
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('a job row names the project it belongs to', (tester) async {
    // The defect the centre exists for: "Export 40%" does not say WHOSE export,
    // and with three projects open that is the only question worth asking.
    await _mount(tester, [
      _job(
        project: 'Episode 01',
        completed: BigInt.from(4),
        total: BigInt.from(10),
      ),
      _job(project: 'Campaign', state: 'succeeded'),
    ]);
    expect(find.text('Episode 01'), findsOneWidget);
    expect(find.text('Campaign'), findsOneWidget);
    expect(find.text('Export · 40% of 10 frames'), findsOneWidget);
    expect(find.text('Work (1 running)'), findsOneWidget);
  });

  testWidgets('a failed job shows what went wrong and offers no cancel', (
    tester,
  ) async {
    var cancelled = 0;
    await _mount(tester, [
      _job(state: 'failed', failureMessage: 'the folder is not writable'),
    ], onCancel: (_) => cancelled++);
    expect(find.text('the folder is not writable'), findsOneWidget);
    // A cancel button on work that has already stopped is a control that cannot
    // do what it says.
    expect(
      find.byKey(const ValueKey('job-center-cancel-episode-01-Export')),
      findsNothing,
    );
    expect(cancelled, 0);
  });

  testWidgets('two projects with one name are told apart by their tab', (
    tester,
  ) async {
    // The displayed name is not an identity. Cancelling by name would stop
    // whichever "Untitled" happened to be first in the map.
    OrJobEntry? stopped;
    await _mount(tester, [
      _job(id: 'first', project: 'Untitled'),
      _job(id: 'second', project: 'Untitled'),
    ], onCancel: (job) => stopped = job);
    await tester.tap(
      find.byKey(const ValueKey('job-center-cancel-second-Export')),
    );
    await tester.pumpAndSettle();
    expect(stopped?.projectId, 'second');
  });

  testWidgets('a running job can be stopped from the centre', (tester) async {
    OrJobEntry? stopped;
    await _mount(tester, [
      _job(project: 'Episode 01'),
    ], onCancel: (job) => stopped = job);
    await tester.tap(
      find.byKey(const ValueKey('job-center-cancel-episode-01-Export')),
    );
    await tester.pumpAndSettle();
    expect(stopped?.projectName, 'Episode 01');
  });

  testWidgets('a bar is drawn only when the engine has a measurement', (
    tester,
  ) async {
    await _mount(tester, [
      _job(
        id: 'measured',
        project: 'Measured',
        completed: BigInt.one,
        total: BigInt.from(4),
      ),
      _job(id: 'unmeasured', project: 'Unmeasured'),
    ]);
    expect(
      find.byKey(const ValueKey('job-center-progress-measured-Export')),
      findsOneWidget,
    );
    // Null, not zero: a bar pinned at 0% claims a measurement nobody made.
    expect(
      find.byKey(const ValueKey('job-center-progress-unmeasured-Export')),
      findsNothing,
    );
  });

  testWidgets('an empty centre says what would appear rather than nothing', (
    tester,
  ) async {
    await _mount(tester, const []);
    expect(find.text('Nothing is running'), findsOneWidget);
    expect(find.byKey(const ValueKey('job-center-empty')), findsOneWidget);
  });

  testWidgets('refresh is offered only when it can be applied', (tester) async {
    await _mount(tester, [_job()]);
    expect(find.byKey(const ValueKey('job-center-refresh')), findsNothing);
    await _mount(tester, [_job()], onRefresh: () {});
    expect(find.byKey(const ValueKey('job-center-refresh')), findsOneWidget);
  });

  // The centre and the export panel must say the same thing about one code.
  //
  // `OrJobEntry.failureMessage` is built in the shell from
  // `exportRefusalSentence(job.errorCode) ?? job.failureMessage`, so the centre
  // reads the same table the panel does. Before that wiring the centre printed the
  // engine's text — `add timed timeline content before exporting` — while the panel
  // printed a sentence for the same refusal.
  test('one code reads the same in the centre and the panel', () {
    const code = 'EXPORT_EMPTY_TIMELINE';
    final sentence = exportRefusalSentence(code);
    expect(sentence, isNotNull, reason: 'the table must know this code');
    final entry = _job(state: 'failed', failureMessage: sentence);
    expect(entry.progressWords, sentence);
    expect(
      entry.progressWords,
      isNot(contains('add timed timeline content')),
      reason: 'the engine text must not reach the centre',
    );
    expect(exportRefusalSentence('A_CODE_THIS_BUILD_DOES_NOT_KNOW'), isNull);
  });
}
