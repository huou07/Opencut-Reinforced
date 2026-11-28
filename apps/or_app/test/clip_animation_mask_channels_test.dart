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

/// Answers the two animation calls the panel makes and records the updates.
class _FakeAnimationGateway implements ProjectGateway {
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

  _FakeAnimationGateway(this.loaded);

  final ProjectClipAnimation loaded;
  final List<ProjectClipAnimation> updates = [];
  int _revision = 1;

  @override
  Future<ProjectClipAnimation> getTimelineClipAnimation(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
  }) async => loaded;

  @override
  Future<ProjectActionResult> updateTimelineClipAnimation(
    ProjectSessionHandle session,
    ProjectReadModel current, {
    required String trackId,
    required String clipId,
    required ProjectClipAnimation animation,
  }) async {
    _revision += 1;
    updates.add(animation);
    return ProjectActionResult(succeeded: true, view: _view(_revision));
  }

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

const _mask = ProjectTimelineMask(
  shape: ProjectMaskShape.ellipse,
  centreXBasisPoints: 4000,
  centreYBasisPoints: 6000,
  widthBasisPoints: 5000,
  heightBasisPoints: 2500,
);

ProjectTimelineVisualSettings _settingsWithMask() =>
    ProjectTimelineVisualSettings.identity.copyWith(mask: _mask);

Future<void> _mount(
  WidgetTester tester,
  _FakeAnimationGateway gateway, {
  ProjectTimelineVisualSettings? staticSettings,
}) async {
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
            staticSettings: staticSettings,
          ),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('a clip with no mask offers no mask channel', (tester) async {
    final gateway = _FakeAnimationGateway(ProjectClipAnimation.empty);
    await _mount(tester, gateway);

    expect(find.byKey(const ValueKey('animation-add-opacity')), findsOneWidget);
    for (final wire in [
      'mask_centre_x',
      'mask_centre_y',
      'mask_width',
      'mask_height',
      'mask_rotation',
    ]) {
      expect(
        find.byKey(ValueKey('animation-add-$wire')),
        findsNothing,
        reason:
            'a mask channel moves a shape, so it cannot be offered on a '
            '$wire control for a clip that has no mask',
      );
    }
  });

  testWidgets('a masked clip offers all five mask channels', (tester) async {
    final gateway = _FakeAnimationGateway(ProjectClipAnimation.empty);
    await _mount(tester, gateway, staticSettings: _settingsWithMask());

    for (final wire in [
      'mask_centre_x',
      'mask_centre_y',
      'mask_width',
      'mask_height',
      'mask_rotation',
    ]) {
      expect(
        find.byKey(ValueKey('animation-add-$wire')),
        findsOneWidget,
        reason: '$wire must be reachable on a masked clip',
      );
    }
  });

  testWidgets('adding a mask keyframe seeds it from the mask on the clip', (
    tester,
  ) async {
    final gateway = _FakeAnimationGateway(ProjectClipAnimation.empty);
    await _mount(tester, gateway, staticSettings: _settingsWithMask());

    final add = find.byKey(const ValueKey('animation-add-mask_width'));
    await tester.ensureVisible(add);
    await tester.pumpAndSettle();
    await tester.tap(add);
    await tester.pumpAndSettle();

    expect(gateway.updates, hasLength(1));
    final written = gateway.updates.single;
    expect(written.maskWidthBasisPoints, hasLength(1));
    expect(
      written.maskWidthBasisPoints.single.value,
      5000,
      reason:
          'the seeded value is the mask the clip already cuts with, not a '
          'default that would jump the shape on the first keyframe',
    );
    expect(
      written.maskWidthBasisPoints.single.at.secondsForDisplay,
      2,
      reason: 'a keyframe lands at the playhead offset from the clip start',
    );
    expect(
      written.maskHeightBasisPoints,
      isEmpty,
      reason:
          'one channel at a time: adding width must not invent height '
          'keyframes',
    );
  });

  testWidgets('mask keyframes on disk are shown and removable', (tester) async {
    final loaded = ProjectClipAnimation.empty.copyWith(
      maskRotationMilliDegrees: [
        ProjectKeyframe(
          at: ProjectRationalTime(BigInt.zero, 1),
          value: 0,
          easing: ProjectKeyframeEasing.linear,
        ),
        ProjectKeyframe(
          at: ProjectRationalTime(BigInt.from(2), 1),
          value: 45000,
          easing: ProjectKeyframeEasing.easeOut,
        ),
      ],
    );
    final gateway = _FakeAnimationGateway(loaded);
    await _mount(tester, gateway, staticSettings: _settingsWithMask());

    expect(
      find.byKey(const ValueKey('animation-keyframe-mask_rotation-0')),
      findsOneWidget,
    );
    expect(
      find.byKey(const ValueKey('animation-keyframe-mask_rotation-1')),
      findsOneWidget,
    );

    final remove = find.descendant(
      of: find.byKey(const ValueKey('animation-keyframe-mask_rotation-1')),
      matching: find.byTooltip('Delete'),
    );
    await tester.ensureVisible(remove);
    await tester.pumpAndSettle();
    await tester.tap(remove);
    await tester.pumpAndSettle();

    expect(gateway.updates, hasLength(1));
    expect(
      gateway.updates.single.maskRotationMilliDegrees,
      hasLength(1),
      reason: 'removing one keyframe leaves the other on the same channel',
    );
  });
}
