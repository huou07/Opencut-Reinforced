import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/screens/keyframe_graph.dart';

void main() {
  ProjectKeyframe key(
    double seconds,
    int value, [
    ProjectKeyframeEasing easing = ProjectKeyframeEasing.linear,
  ]) => ProjectKeyframe(
    at: ProjectRationalTime(BigInt.from((seconds * 1000).round()), 1000),
    value: value,
    easing: easing,
  );

  test('the graph sampler matches the engine easing shapes', () {
    expect(
      keyframeEasingShape(ProjectKeyframeEasing.linear, 0.5),
      closeTo(0.5, 1e-9),
    );
    expect(
      keyframeEasingShape(ProjectKeyframeEasing.easeIn, 0.5),
      closeTo(0.125, 1e-9),
    );
    expect(
      keyframeEasingShape(ProjectKeyframeEasing.easeOut, 0.5),
      closeTo(0.875, 1e-9),
    );
    expect(
      keyframeEasingShape(ProjectKeyframeEasing.easeInOut, 0.5),
      closeTo(0.5, 1e-9),
    );
    expect(keyframeEasingShape(ProjectKeyframeEasing.constant, 0.99), 0);
    expect(keyframeEasingShape(ProjectKeyframeEasing.constant, 1), 1);
    expect(
      keyframeEasingShape(ProjectKeyframeEasing.easeOutBounce, 0),
      closeTo(0, 1e-9),
    );
    expect(
      keyframeEasingShape(ProjectKeyframeEasing.easeOutBounce, 1),
      closeTo(1, 1e-9),
    );
    // The segment inherits the left key's easing, like the engine's sampler.
    final points = [
      key(0, 0, ProjectKeyframeEasing.easeIn),
      key(2, 100),
      key(4, 100),
    ];
    expect(
      keyframeTrackValue(points, 1, fallback: 0),
      13,
    ); // 100 * 0.5^3 = 12.5, rounded
    expect(keyframeTrackValue(points, 4, fallback: 0), 100);
  });

  testWidgets('tapping empty graph space adds a point and dragging moves it', (
    tester,
  ) async {
    var points = [key(0, 10000)];
    List<ProjectKeyframe>? latest;
    final graphKey = GlobalKey();
    Widget build() => MaterialApp(
      home: Scaffold(
        body: StatefulBuilder(
          builder: (context, setState) => Column(
            children: [
              KeyframeGraph(
                key: graphKey,
                points: points,
                clipSeconds: 4,
                playheadSeconds: 0,
                minimum: 0,
                maximum: 10000,
                fieldKey: 'opacity',
                enabled: true,
                onChanged: (next) {
                  latest = next;
                  setState(() => points = next);
                },
                displayValue: (value) => '$value',
                humanRange: '0 to 10000',
              ),
            ],
          ),
        ),
      ),
    );
    await tester.pumpWidget(build());
    final graph = tester.getRect(
      find.byKey(const ValueKey('animation-graph-opacity')),
    );
    // Press at 50% across and 30% down, then drag to 50% and 20%.
    final start = Offset(
      graph.left + graph.width * 0.5,
      graph.top + graph.height * 0.3,
    );
    final end = Offset(
      graph.left + graph.width * 0.5,
      graph.top + graph.height * 0.2,
    );
    final gesture = await tester.startGesture(start);
    await gesture.moveTo(end);
    await gesture.up();
    await tester.pumpAndSettle();
    expect(latest, isNotNull);
    expect(points.length, 2);
    expect(points[1].at.secondsForDisplay, closeTo(2.0, 0.02));
    expect(points[1].value, 8000);

    // The new point is selected: the easing chip row is visible and changes it.
    final easeIn = find.byKey(
      const ValueKey('animation-graph-easing-opacity-ease_in'),
    );
    expect(easeIn, findsOneWidget);
    await tester.tap(easeIn);
    await tester.pumpAndSettle();
    expect(points[1].easing, ProjectKeyframeEasing.easeIn);
  });
}
