import '../project/project_gateway.dart';

/// One playhead position after marker snapping, and the marker it caught.
class PlayheadMarkerSnap {
  const PlayheadMarkerSnap({required this.time, this.marker});

  final ProjectRationalTime time;
  final ProjectTimelineMarker? marker;
}

/// The point a scrubbed playhead resolves to when snapping is on.
///
/// The tolerance is the same quarter second `timeline.snap` uses for clip
/// edges, so a cut lands on the same beat an edge does. The marker's exact
/// rational time is returned, not a rounded millisecond.
PlayheadMarkerSnap snapPlayheadToMarker(
  ProjectRationalTime target,
  Iterable<ProjectTimelineMarker> markers, {
  double toleranceSeconds = 0.25,
}) {
  final targetSeconds = target.secondsForDisplay;
  if (!targetSeconds.isFinite) {
    return PlayheadMarkerSnap(time: target);
  }
  ProjectTimelineMarker? best;
  var bestDistance = toleranceSeconds;
  for (final marker in markers) {
    final markerSeconds = marker.timelineTime.secondsForDisplay;
    if (!markerSeconds.isFinite) continue;
    final distance = (markerSeconds - targetSeconds).abs();
    if (distance <= bestDistance) {
      bestDistance = distance;
      best = marker;
    }
  }
  return best == null
      ? PlayheadMarkerSnap(time: target)
      : PlayheadMarkerSnap(time: best.timelineTime, marker: best);
}
