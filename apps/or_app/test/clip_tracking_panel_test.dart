import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/screens/clip_animation_panel.dart';

ProjectReadModel _view(int revision) => ProjectReadModel(
  projectId: 'project-1',
  projectInstanceId: 'instance-1',
  revision: BigInt.from(revision),
  name: 'Project',
  dirty: false,
  descriptorPath: '/tmp/project.orproj',
);

class _Session implements ProjectSessionHandle {}

/// Records the walks the panel asked for, and answers with a fixed result.
class _FakeTrackingGateway implements ProjectGateway {
  @override
  Future<ProjectActionResult> insertTimelineCompoundClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String sequenceId,
    required ProjectRationalTime timelineStart,
    required ProjectRationalTime timelineDuration,
  }) async => const ProjectActionResult(succeeded: true);

  @override
  Future<ProjectSequenceList> listProjectSequences(
    ProjectSessionHandle session,
  ) async => ProjectSequenceList(
    projectId: 'project',
    projectInstanceId: 'instance',
    projectRevision: 0,
    items: const [],
  );

  _FakeTrackingGateway({
    this.result = const ProjectClipTracking(succeeded: true),
  });

  final ProjectClipTracking result;
  final List<bool> walks = [];

  @override
  Future<ProjectClipTracking> trackTimelineClip(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required bool stabilise,
    int strideFrames = 1,
  }) async {
    walks.add(stabilise);
    return result;
  }

  @override
  Future<ProjectClipAnimation> getTimelineClipAnimation(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
  }) async => ProjectClipAnimation.empty;

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

Future<void> _mount(WidgetTester tester, _FakeTrackingGateway gateway) async {
  await tester.pumpWidget(
    MaterialApp(
      theme: ThemeData.dark(),
      home: Scaffold(
        body: SingleChildScrollView(
          child: ClipAnimationPanel(
            gateway: gateway,
            session: _Session(),
            project: _view(1),
            trackId: 'track-1',
            clipId: 'clip-1',
            clipStart: ProjectRationalTime(BigInt.zero, 1),
            clipDuration: ProjectRationalTime(BigInt.from(4), 1),
            playhead: ProjectRationalTime(BigInt.from(2), 1),
          ),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

void main() {
  testWidgets(
    'following motion asks the bridge for a track, not a stabilisation',
    (tester) async {
      final gateway = _FakeTrackingGateway();
      await _mount(tester, gateway);

      final follow = find.byKey(const ValueKey('animation-track'));
      await tester.ensureVisible(follow);
      await tester.pumpAndSettle();
      await tester.tap(follow);
      await tester.pumpAndSettle();

      expect(
        gateway.walks,
        [false],
        reason:
            'the Follow motion button must ask for a track: a stabilisation '
            'written by that button would be the opposite of what it says',
      );
    },
  );

  testWidgets('steadying the shot asks for a stabilisation', (tester) async {
    final gateway = _FakeTrackingGateway();
    await _mount(tester, gateway);

    final steady = find.byKey(const ValueKey('animation-stabilise'));
    await tester.ensureVisible(steady);
    await tester.pumpAndSettle();
    await tester.tap(steady);
    await tester.pumpAndSettle();

    expect(gateway.walks, [true]);
  });

  testWidgets(
    'a walk says how far the picture moved and over how many frames',
    (tester) async {
      final gateway = _FakeTrackingGateway(
        result: const ProjectClipTracking(
          succeeded: true,
          keyframes: 20,
          movedPixelsX: -108,
          movedPixelsY: 2,
          measuredFrames: 20,
        ),
      );
      await _mount(tester, gateway);

      expect(
        find.byKey(const ValueKey('animation-track-result')),
        findsNothing,
        reason: 'nothing has been measured yet, so there is nothing to say',
      );

      final follow = find.byKey(const ValueKey('animation-track'));
      await tester.ensureVisible(follow);
      await tester.pumpAndSettle();
      await tester.tap(follow);
      await tester.pumpAndSettle();

      final result = find.byKey(const ValueKey('animation-track-result'));
      expect(result, findsOneWidget);
      expect(
        tester.widget<Text>(result).data,
        contains('Followed 20 frames as 20 keyframes'),
        reason:
            'the sentence is the number an operator checks a track against: '
            'a panel showing only a keyframe count would look the same for a '
            'track that locked onto nothing',
      );
      expect(tester.widget<Text>(result).data, contains('-108'));
    },
  );

  testWidgets('a refused walk says why instead of claiming it worked', (
    tester,
  ) async {
    final gateway = _FakeTrackingGateway(
      result: const ProjectClipTracking(
        succeeded: false,
        errorCode: 'NO_SEQUENCE_RATE',
        message: 'This sequence has no frame rate to sample at.',
      ),
    );
    await _mount(tester, gateway);

    final follow = find.byKey(const ValueKey('animation-track'));
    await tester.ensureVisible(follow);
    await tester.pumpAndSettle();
    await tester.tap(follow);
    await tester.pumpAndSettle();

    final result = tester.widget<Text>(
      find.byKey(const ValueKey('animation-track-result')),
    );
    // The app's own sentence, not the bridge's. The bridge says "This sequence has
    // no frame rate to sample at." — true, in the engine's voice, and it does not say
    // where the setting lives. Every other refusal in the window is asked of
    // `projectErrorMessage`; this one was the exception, and it read as a log line
    // under a button.
    expect(result.data, contains('Set a frame rate in the sequence settings'));
    expect(result.data, isNot(contains('to sample at')));
  });

  testWidgets('a walk the engine answers in a fragment reads as a sentence', (
    tester,
  ) async {
    // `TRACKING_FAILED` carries the estimator's own Display text:
    // `the tracked patch is too small to measure`, `the search radius leaves no part
    // of the patch inside the frame`. That is what `ProjectClipTracking.summary`
    // printed verbatim under the Follow button.
    final gateway = _FakeTrackingGateway(
      result: const ProjectClipTracking(
        succeeded: false,
        errorCode: 'TRACKING_FAILED',
        message: 'the tracked patch is too small to measure',
      ),
    );
    await _mount(tester, gateway);

    final follow = find.byKey(const ValueKey('animation-track'));
    await tester.ensureVisible(follow);
    await tester.pumpAndSettle();
    await tester.tap(follow);
    await tester.pumpAndSettle();

    final text = tester
        .widget<Text>(find.byKey(const ValueKey('animation-track-result')))
        .data;
    expect(text, isNot(contains('the tracked patch is too small')));
    expect(text, contains('Shorten the clip'));
  });

  testWidgets('a refusal the table does not know is still visible', (
    tester,
  ) async {
    final gateway = _FakeTrackingGateway(
      result: const ProjectClipTracking(
        succeeded: false,
        errorCode: 'TRACKING_SOMETHING_NEW',
        message: 'the walker said something nobody has named yet',
      ),
    );
    await _mount(tester, gateway);

    final follow = find.byKey(const ValueKey('animation-track'));
    await tester.ensureVisible(follow);
    await tester.pumpAndSettle();
    await tester.tap(follow);
    await tester.pumpAndSettle();

    final text = tester
        .widget<Text>(find.byKey(const ValueKey('animation-track-result')))
        .data;
    expect(text, 'the walker said something nobody has named yet');
  });
}
