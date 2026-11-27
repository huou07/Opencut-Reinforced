import 'package:flutter_test/flutter_test.dart';

import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/project/timeline_drop.dart';

void main() {
  test('a landing is placed in overwrite, an append is not', () {
    // The rule this pins: the default `insert` mode refuses an overlap outright,
    // so a card dropped on top of an existing clip would be rejected for doing
    // exactly what the gesture asked. `overwrite` splits what it lands in.
    final landing = ProjectRationalTime(BigInt.from(3), 1);
    expect(
      insertModeForDrop(landing),
      'overwrite',
      reason: 'a drop that names a moment must be allowed to land on one',
    );
    expect(
      insertModeForDrop(null),
      isNull,
      reason: 'an append must not overwrite anything: the content end is free',
    );
  });

  test('a landing time keeps the resolution a gesture has', () {
    expect(
      droppedTimelineStart(3.0)?.canonical,
      ProjectRationalTime(BigInt.from(3), 1).canonical,
    );
    // A drag reports whole pixels, so the measured seconds arrive as a long
    // double. The command takes a rational, and rounding to milliseconds is the
    // finest thing a gesture can mean — it is not a snap to any stored boundary.
    expect(
      droppedTimelineStart(1.23456)?.canonical,
      ProjectRationalTime(BigInt.from(1235), 1000).canonical,
    );
    expect(
      droppedTimelineStart(0)?.canonical,
      ProjectRationalTime(BigInt.zero, 1).canonical,
    );
  });

  test('a position that is not a time does not become one', () {
    // Every one of these would place a clip somewhere nobody pointed at.
    expect(droppedTimelineStart(null), isNull);
    expect(droppedTimelineStart(double.nan), isNull);
    expect(droppedTimelineStart(double.infinity), isNull);
    expect(droppedTimelineStart(-1), isNull);
  });
}
