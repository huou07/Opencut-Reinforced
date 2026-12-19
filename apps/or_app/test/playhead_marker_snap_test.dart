import 'package:flutter_test/flutter_test.dart';
import 'package:or_app/project/project_gateway.dart';
import 'package:or_app/support/timeline_snap.dart';

void main() {
  ProjectRationalTime time(String value) =>
      ProjectRationalTime.tryParse(value)!;
  ProjectTimelineMarker marker(String id, String value) =>
      ProjectTimelineMarker(markerId: id, timelineTime: time(value), label: id);

  test('a playhead within the quarter second lands on the marker', () {
    final beat = marker('Beat 1', '5/1');
    final result = snapPlayheadToMarker(time('51/10'), [beat]);
    expect(result.marker?.markerId, 'Beat 1');
    expect(result.time.canonical, beat.timelineTime.canonical);
  });

  test('the marker rational is kept, not rounded to milliseconds', () {
    final beat = marker('Beat 2', '2241/1000');
    final result = snapPlayheadToMarker(time('112/50'), [beat]);
    expect(result.time.canonical, '2241/1000');
  });

  test('a playhead outside the quarter second stays where it was', () {
    final target = time('13/2');
    final result = snapPlayheadToMarker(target, [marker('Beat 3', '6/1')]);
    expect(result.marker, isNull);
    expect(result.time.canonical, target.canonical);
  });

  test('the closest marker wins when two are in range', () {
    final result = snapPlayheadToMarker(time('50/10'), [
      marker('far', '48/10'),
      marker('near', '505/100'),
    ]);
    expect(result.marker?.markerId, 'near');
  });
}
